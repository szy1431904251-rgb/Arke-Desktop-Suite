use arke_core::{PhysicalDiskHealth, SmartAttr};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_STORAGE_PREDICT_FAILURE,
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::core::PCWSTR;

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[repr(C)]
struct StoragePredictFailure {
    predict_failure: u32,
    vendor_specific: [u8; 512],
}

fn bus_type_name(bus: i32) -> &'static str {
    match bus {
        1 => "SCSI",
        3 => "ATA",
        7 => "USB",
        11 => "SATA",
        17 => "NVMe",
        _ => "Storage",
    }
}

fn read_cstr_at(buf: &[u8], offset: u32) -> String {
    let off = offset as usize;
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    let slice = &buf[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

pub fn probe_physical_disks() -> Vec<PhysicalDiskHealth> {
    let mut out = Vec::new();
    for idx in 0..8u32 {
        let path_w = wide(&format!(r"\\.\PhysicalDrive{idx}"));
        // Zero access rights allows querying model, bus type, and size WITHOUT admin!
        let Ok(h) = (unsafe {
            CreateFileW(
                PCWSTR(path_w.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        }) else {
            continue;
        };
        let _g = HandleGuard(h);

        let mut model = format!("PhysicalDrive{idx}");
        let mut bus_type = "Storage".to_string();
        let mut size_bytes = 0u64;

        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut desc_buf = vec![0u8; 1024];
        let mut bytes_ret = 0u32;
        if unsafe {
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some((&query as *const STORAGE_PROPERTY_QUERY).cast()),
                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(desc_buf.as_mut_ptr().cast()),
                desc_buf.len() as u32,
                Some(&mut bytes_ret),
                None,
            )
        }
        .is_ok()
            && bytes_ret as usize >= std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>()
        {
            let desc = unsafe { &*(desc_buf.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()) };
            let vendor = read_cstr_at(&desc_buf, desc.VendorIdOffset);
            let prod = read_cstr_at(&desc_buf, desc.ProductIdOffset);
            let full = if !vendor.is_empty() && !prod.is_empty() {
                format!("{vendor} {prod}")
            } else if !prod.is_empty() {
                prod
            } else {
                model.clone()
            };
            model = full;
            bus_type = bus_type_name(desc.BusType.0).to_string();
        }

        let mut geom_buf = [0u8; 256];
        if unsafe {
            DeviceIoControl(
                h,
                IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
                None,
                0,
                Some(geom_buf.as_mut_ptr().cast()),
                geom_buf.len() as u32,
                Some(&mut bytes_ret),
                None,
            )
        }
        .is_ok()
            && bytes_ret as usize >= std::mem::size_of::<DISK_GEOMETRY_EX>()
        {
            let geom = unsafe { &*(geom_buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
            size_bytes = geom.DiskSize.max(0) as u64;
        }

        // Try SMART attributes (requires admin; silently skipped for standard users)
        let mut health_ok = true;
        let mut temperature_c = None;
        let mut power_on_hours = None;
        let mut wear_left_pct = None;
        let mut attrs = Vec::new();

        if let Ok(ah) = unsafe {
            CreateFileW(
                PCWSTR(path_w.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        } {
            let _ag = HandleGuard(ah);
            let mut pred = StoragePredictFailure {
                predict_failure: 0,
                vendor_specific: [0; 512],
            };
            let mut bret = 0u32;
            if unsafe {
                DeviceIoControl(
                    ah,
                    IOCTL_STORAGE_PREDICT_FAILURE,
                    None,
                    0,
                    Some((&mut pred as *mut StoragePredictFailure).cast()),
                    std::mem::size_of::<StoragePredictFailure>() as u32,
                    Some(&mut bret),
                    None,
                )
            }
            .is_ok()
            {
                health_ok = pred.predict_failure == 0;
                // Parse standard 12-byte ATA SMART attribute entries starting at offset 2
                let data = &pred.vendor_specific;
                for i in 0..30usize {
                    let off = 2 + i * 12;
                    if off + 12 > data.len() {
                        break;
                    }
                    let id = data[off];
                    if id == 0 {
                        continue;
                    }
                    let current = data[off + 3];
                    let worst = data[off + 4];
                    let raw = u64::from_le_bytes([
                        data[off + 5],
                        data[off + 6],
                        data[off + 7],
                        data[off + 8],
                        data[off + 9],
                        data[off + 10],
                        0,
                        0,
                    ]);
                    let name = smart_attr_name(id);
                    if id == 0xC2 || id == 0xBE {
                        let temp = (raw & 0xFF) as i32;
                        if (1..=110).contains(&temp) {
                            temperature_c = Some(temp);
                        }
                    } else if id == 0x09 {
                        power_on_hours = Some(raw & 0xFFFF_FFFF);
                    } else if matches!(id, 0xE7 | 0xE9 | 0xB1) && current <= 100 {
                        wear_left_pct = Some(current);
                    }
                    attrs.push(SmartAttr {
                        id,
                        name,
                        current,
                        worst,
                        raw_value: raw,
                    });
                }
            }
        }

        out.push(PhysicalDiskHealth {
            index: idx,
            model,
            bus_type,
            size_bytes,
            health_ok,
            temperature_c,
            power_on_hours,
            wear_left_pct,
            attrs,
        });
    }
    out
}

fn smart_attr_name(id: u8) -> &'static str {
    match id {
        0x01 => "读取错误率",
        0x05 => "重映射扇区计数",
        0x09 => "通电时间 (小时)",
        0x0C => "通电周期计数",
        0xB1 => "磨损度/剩余寿命",
        0xBB => "报告的不可纠正错误",
        0xBE => "气流温度",
        0xC2 => "温度 (°C)",
        0xC5 => "当前待映射扇区",
        0xC6 => "离线不可纠正扇区",
        0xE7 => "SSD 剩余寿命",
        0xE9 => "介质磨损指标",
        0xF1 => "累计写入主机字节",
        0xF2 => "累计读取主机字节",
        _ => "SMART 属性",
    }
}
