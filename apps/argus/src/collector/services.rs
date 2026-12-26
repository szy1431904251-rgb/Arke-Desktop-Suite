use arke_core::{ServiceItem, ServiceStartType, ServiceState};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_MORE_DATA, GetLastError};
use windows::Win32::Storage::FileSystem::DELETE;
use windows::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, DeleteService,
    ENUM_SERVICE_STATUS_PROCESSW, ENUM_SERVICE_TYPE, EnumServicesStatusExW, OpenSCManagerW,
    OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, SC_ENUM_PROCESS_INFO, SC_HANDLE,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP,
    SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR, SERVICE_NO_CHANGE, SERVICE_PAUSED,
    SERVICE_QUERY_CONFIG, SERVICE_RUNNING, SERVICE_START, SERVICE_START_PENDING,
    SERVICE_STATE_ALL, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOP_PENDING, SERVICE_STOPPED,
    SERVICE_WIN32, StartServiceW,
};
use windows::core::PCWSTR;

struct ScGuard(SC_HANDLE);
impl Drop for ScGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub enum ServiceOp {
    Start,
    Stop,
    Restart,
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

unsafe fn read_pwstr(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
        if len > 1024 {
            break;
        }
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
}

pub fn enumerate_services() -> Vec<ServiceItem> {
    let Ok(scm) = (unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE) }) else {
        return Vec::new();
    };
    let _scm_guard = ScGuard(scm);

    let mut needed = 0u32;
    let mut count = 0u32;
    let mut resume = 0u32;
    let _ = unsafe {
        EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut needed,
            &mut count,
            Some(&mut resume),
            PCWSTR::null(),
        )
    };
    if needed == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; needed as usize + 4096];
    resume = 0;
    let ok = unsafe {
        EnumServicesStatusExW(
            scm,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buf),
            &mut needed,
            &mut count,
            Some(&mut resume),
            PCWSTR::null(),
        )
    };
    if ok.is_err() && unsafe { GetLastError() } != ERROR_MORE_DATA {
        return Vec::new();
    }

    let entries = unsafe {
        std::slice::from_raw_parts(
            buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
            count as usize,
        )
    };
    let mut items = Vec::with_capacity(entries.len());
    for e in entries {
        let name = unsafe { read_pwstr(e.lpServiceName.0) };
        let display_name = unsafe { read_pwstr(e.lpDisplayName.0) };
        let state = match e.ServiceStatusProcess.dwCurrentState {
            SERVICE_RUNNING => ServiceState::Running,
            SERVICE_STOPPED => ServiceState::Stopped,
            SERVICE_START_PENDING => ServiceState::StartPending,
            SERVICE_STOP_PENDING => ServiceState::StopPending,
            SERVICE_PAUSED => ServiceState::Paused,
            _ => ServiceState::Unknown,
        };
        let start_type = query_start_type(scm, &name);
        items.push(ServiceItem {
            name,
            display_name,
            state,
            start_type,
            pid: e.ServiceStatusProcess.dwProcessId,
        });
    }
    items
}

fn query_start_type(scm: SC_HANDLE, name: &str) -> ServiceStartType {
    let wn = wide(name);
    let Ok(svc) = (unsafe { OpenServiceW(scm, PCWSTR(wn.as_ptr()), SERVICE_QUERY_CONFIG) }) else {
        return ServiceStartType::Other;
    };
    let _g = ScGuard(svc);
    let mut needed = 0u32;
    let _ = unsafe { QueryServiceConfigW(svc, None, 0, &mut needed) };
    if needed == 0 || needed > 32 * 1024 {
        return ServiceStartType::Other;
    }
    let mut buf = vec![0u8; needed as usize];
    let cfg_ptr = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    if unsafe { QueryServiceConfigW(svc, Some(cfg_ptr), needed, &mut needed) }.is_err() {
        return ServiceStartType::Other;
    }
    match unsafe { (*cfg_ptr).dwStartType } {
        SERVICE_AUTO_START => ServiceStartType::Auto,
        SERVICE_DEMAND_START => ServiceStartType::Manual,
        SERVICE_DISABLED => ServiceStartType::Disabled,
        _ => ServiceStartType::Other,
    }
}

pub fn control_service(name: &str, op: ServiceOp) -> Result<(), (String, bool)> {
    let access = match op {
        ServiceOp::Start => SERVICE_START,
        ServiceOp::Stop => SERVICE_STOP,
        ServiceOp::Restart => SERVICE_START | SERVICE_STOP,
    };
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE) }
        .map_err(|_| err_elev("打开服务管理器"))?;
    let _scm_g = ScGuard(scm);
    let wn = wide(name);
    let svc = unsafe { OpenServiceW(scm, PCWSTR(wn.as_ptr()), access) }
        .map_err(|_| err_elev(&format!("操作服务 {name}")))?;
    let _svc_g = ScGuard(svc);

    match op {
        ServiceOp::Start => {
            unsafe { StartServiceW(svc, None) }.map_err(|_| err_elev(&format!("启动服务 {name}")))
        }
        ServiceOp::Stop => {
            let mut status = SERVICE_STATUS::default();
            unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut status) }
                .map_err(|_| err_elev(&format!("停止服务 {name}")))
        }
        ServiceOp::Restart => {
            let mut status = SERVICE_STATUS::default();
            let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut status) };
            std::thread::sleep(std::time::Duration::from_millis(450));
            unsafe { StartServiceW(svc, None) }.map_err(|_| err_elev(&format!("重启服务 {name}")))
        }
    }
}

pub fn change_service_start_type(name: &str, start_type: ServiceStartType) -> Result<(), (String, bool)> {
    let st_val = match start_type {
        ServiceStartType::Auto => SERVICE_AUTO_START,
        ServiceStartType::Manual => SERVICE_DEMAND_START,
        ServiceStartType::Disabled => SERVICE_DISABLED,
        ServiceStartType::Other => return Err(("不支持的启动类型".into(), false)),
    };
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE) }
        .map_err(|_| err_elev("打开服务管理器"))?;
    let _scm_g = ScGuard(scm);
    let wn = wide(name);
    let svc = unsafe { OpenServiceW(scm, PCWSTR(wn.as_ptr()), SERVICE_CHANGE_CONFIG) }
        .map_err(|_| err_elev(&format!("修改服务 {name}")))?;
    let _svc_g = ScGuard(svc);
    unsafe {
        ChangeServiceConfigW(
            svc,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            st_val,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .map_err(|_| err_elev(&format!("修改启动类型 {name}")))
}

pub fn delete_service(name: &str) -> Result<(), (String, bool)> {
    let scm = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ENUMERATE_SERVICE) }
        .map_err(|_| err_elev("打开服务管理器"))?;
    let _scm_g = ScGuard(scm);
    let wn = wide(name);
    let svc = unsafe { OpenServiceW(scm, PCWSTR(wn.as_ptr()), DELETE.0) }
        .map_err(|_| err_elev(&format!("删除服务 {name}")))?;
    let _svc_g = ScGuard(svc);
    unsafe { DeleteService(svc) }.map_err(|_| err_elev(&format!("删除服务 {name}")))
}

fn err_elev(label: &str) -> (String, bool) {
    let err = unsafe { GetLastError() };
    if err == ERROR_ACCESS_DENIED {
        (format!("{label}：需要管理员权限"), true)
    } else {
        (format!("{label} 失败 (code={})", err.0), false)
    }
}
