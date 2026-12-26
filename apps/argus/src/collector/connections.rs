use arke_core::{NetConnectionRow, NetProtocol, TcpConnState};
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP_STATE_DELETE_TCB, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_LH, MIB_TCPTABLE_OWNER_PID, MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
    SetTcpEntry, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

fn port_from_dw(dw: u32) -> u16 {
    u16::from_be(dw as u16)
}

fn state_from_u32(st: u32) -> TcpConnState {
    match st {
        2 => TcpConnState::Listen,
        3 => TcpConnState::SynSent,
        5 => TcpConnState::Established,
        8 => TcpConnState::CloseWait,
        11 => TcpConnState::TimeWait,
        _ => TcpConnState::Other,
    }
}

pub fn enumerate_connections(proc_map: &HashMap<u32, (String, String)>) -> Vec<NetConnectionRow> {
    let mut out = Vec::with_capacity(256);
    collect_tcp4(&mut out, proc_map);
    collect_tcp6(&mut out, proc_map);
    collect_udp4(&mut out, proc_map);
    collect_udp6(&mut out, proc_map);
    out
}

fn proc_info(proc_map: &HashMap<u32, (String, String)>, pid: u32) -> (String, String) {
    if pid == 0 {
        return ("无所属进程 (Idle)".to_string(), String::new());
    }
    proc_map
        .get(&pid)
        .cloned()
        .unwrap_or_else(|| (format!("PID {pid}"), String::new()))
}

fn collect_tcp4(out: &mut Vec<NetConnectionRow>, proc_map: &HashMap<u32, (String, String)>) {
    let mut size = 0u32;
    let _ = unsafe {
        GetExtendedTcpTable(None, &mut size, false, AF_INET.0 as u32, TCP_TABLE_OWNER_PID_ALL, 0)
    };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u8; size as usize + 2048];
    let mut cap = buf.len() as u32;
    if unsafe {
        GetExtendedTcpTable(
            Some(buf.as_mut_ptr().cast()),
            &mut cap,
            false,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    } != 0
    {
        return;
    }
    unsafe {
        let table = &*(buf.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>());
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
        for r in rows {
            let (name, path) = proc_info(proc_map, r.dwOwningPid);
            out.push(NetConnectionRow {
                proto: NetProtocol::Tcp4,
                local_addr: Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).to_string(),
                local_port: port_from_dw(r.dwLocalPort),
                remote_addr: Ipv4Addr::from(r.dwRemoteAddr.to_ne_bytes()).to_string(),
                remote_port: port_from_dw(r.dwRemotePort),
                state: Some(state_from_u32(r.dwState)),
                pid: r.dwOwningPid,
                process_name: name,
                process_path: path,
                raw_local_ip4: r.dwLocalAddr,
                raw_remote_ip4: r.dwRemoteAddr,
            });
        }
    }
}

fn collect_tcp6(out: &mut Vec<NetConnectionRow>, proc_map: &HashMap<u32, (String, String)>) {
    let mut size = 0u32;
    let _ = unsafe {
        GetExtendedTcpTable(None, &mut size, false, AF_INET6.0 as u32, TCP_TABLE_OWNER_PID_ALL, 0)
    };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u8; size as usize + 2048];
    let mut cap = buf.len() as u32;
    if unsafe {
        GetExtendedTcpTable(
            Some(buf.as_mut_ptr().cast()),
            &mut cap,
            false,
            AF_INET6.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    } != 0
    {
        return;
    }
    unsafe {
        let table = &*(buf.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>());
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
        for r in rows {
            let (name, path) = proc_info(proc_map, r.dwOwningPid);
            out.push(NetConnectionRow {
                proto: NetProtocol::Tcp6,
                local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                local_port: port_from_dw(r.dwLocalPort),
                remote_addr: Ipv6Addr::from(r.ucRemoteAddr).to_string(),
                remote_port: port_from_dw(r.dwRemotePort),
                state: Some(state_from_u32(r.dwState)),
                pid: r.dwOwningPid,
                process_name: name,
                process_path: path,
                raw_local_ip4: 0,
                raw_remote_ip4: 0,
            });
        }
    }
}

fn collect_udp4(out: &mut Vec<NetConnectionRow>, proc_map: &HashMap<u32, (String, String)>) {
    let mut size = 0u32;
    let _ = unsafe {
        GetExtendedUdpTable(None, &mut size, false, AF_INET.0 as u32, UDP_TABLE_OWNER_PID, 0)
    };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u8; size as usize + 1024];
    let mut cap = buf.len() as u32;
    if unsafe {
        GetExtendedUdpTable(
            Some(buf.as_mut_ptr().cast()),
            &mut cap,
            false,
            AF_INET.0 as u32,
            UDP_TABLE_OWNER_PID,
            0,
        )
    } != 0
    {
        return;
    }
    unsafe {
        let table = &*(buf.as_ptr().cast::<MIB_UDPTABLE_OWNER_PID>());
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
        for r in rows {
            let (name, path) = proc_info(proc_map, r.dwOwningPid);
            out.push(NetConnectionRow {
                proto: NetProtocol::Udp4,
                local_addr: Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).to_string(),
                local_port: port_from_dw(r.dwLocalPort),
                remote_addr: "*".to_string(),
                remote_port: 0,
                state: None,
                pid: r.dwOwningPid,
                process_name: name,
                process_path: path,
                raw_local_ip4: r.dwLocalAddr,
                raw_remote_ip4: 0,
            });
        }
    }
}

fn collect_udp6(out: &mut Vec<NetConnectionRow>, proc_map: &HashMap<u32, (String, String)>) {
    let mut size = 0u32;
    let _ = unsafe {
        GetExtendedUdpTable(None, &mut size, false, AF_INET6.0 as u32, UDP_TABLE_OWNER_PID, 0)
    };
    if size == 0 {
        return;
    }
    let mut buf = vec![0u8; size as usize + 1024];
    let mut cap = buf.len() as u32;
    if unsafe {
        GetExtendedUdpTable(
            Some(buf.as_mut_ptr().cast()),
            &mut cap,
            false,
            AF_INET6.0 as u32,
            UDP_TABLE_OWNER_PID,
            0,
        )
    } != 0
    {
        return;
    }
    unsafe {
        let table = &*(buf.as_ptr().cast::<MIB_UDP6TABLE_OWNER_PID>());
        let rows = std::slice::from_raw_parts(table.table.as_ptr(), table.dwNumEntries as usize);
        for r in rows {
            let (name, path) = proc_info(proc_map, r.dwOwningPid);
            out.push(NetConnectionRow {
                proto: NetProtocol::Udp6,
                local_addr: Ipv6Addr::from(r.ucLocalAddr).to_string(),
                local_port: port_from_dw(r.dwLocalPort),
                remote_addr: "*".to_string(),
                remote_port: 0,
                state: None,
                pid: r.dwOwningPid,
                process_name: name,
                process_path: path,
                raw_local_ip4: 0,
                raw_remote_ip4: 0,
            });
        }
    }
}

pub fn close_tcp4_connection(conn: &NetConnectionRow) -> Result<(), (String, bool)> {
    if conn.proto != NetProtocol::Tcp4 {
        return Err(("当前仅支持断开 IPv4 TCP 连接".into(), false));
    }
    let mut row = MIB_TCPROW_LH::default();
    row.Anonymous.dwState = MIB_TCP_STATE_DELETE_TCB.0 as u32;
    row.dwLocalAddr = conn.raw_local_ip4;
    row.dwLocalPort = (conn.local_port.to_be()) as u32;
    row.dwRemoteAddr = conn.raw_remote_ip4;
    row.dwRemotePort = (conn.remote_port.to_be()) as u32;
    let code = unsafe { SetTcpEntry(&row) };
    if code == 0 {
        Ok(())
    } else if code == 5 || code == 317 {
        Err(("断开连接需要管理员权限".into(), true))
    } else {
        Err((format!("断开连接失败 (code={code})"), false))
    }
}
