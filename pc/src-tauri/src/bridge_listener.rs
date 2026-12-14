//! Check one IPv4 listener snapshot against an already-owned Bridge child.
//! A matching snapshot is not permission to adopt or stop a process.

const ROW_WORDS: usize = 6;
const LISTEN: u32 = 2;

// Parse the DWORD buffer without taking references to the variable-length
// trailing array. The Windows bindings below check this layout at compile time.
fn table_owns_pair(table: &[u32], pid: u32, hook: u16, bus: u16) -> bool {
    if pid <= 1 || hook == 0 || bus == 0 || hook == bus {
        return false;
    }
    let Some((&count, words)) = table.split_first() else {
        return false;
    };
    let Some(rows) = (count as usize)
        .checked_mul(ROW_WORDS)
        .and_then(|len| words.get(..len))
    else {
        return false;
    };
    let mut found_hook = false;
    let mut found_bus = false;
    for row in rows.chunks_exact(ROW_WORDS) {
        // The address is stored as four network-order bytes. Only the low
        // 16 bits of dwLocalPort carry the network-order port number.
        let port = u16::from_be(row[2] as u16);
        if port != hook && port != bus {
            continue;
        }
        if row[0] != LISTEN || row[1].to_ne_bytes() != [127, 0, 0, 1] || row[5] != pid {
            return false;
        }
        found_hook |= port == hook;
        found_bus |= port == bus;
        // Keep scanning after both matches: a wildcard or a second owner
        // later in the same snapshot makes the pair ambiguous.
    }
    found_hook && found_bus
}

#[cfg(windows)]
pub(super) fn owns_pair(pid: u32, hook: u16, bus: u16) -> bool {
    use std::mem::{offset_of, size_of, size_of_val};
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCPROW_OWNER_PID as Row, MIB_TCPTABLE_OWNER_PID as Table,
            MIB_TCP_STATE_LISTEN, TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::AF_INET,
    };
    const WORD: usize = size_of::<u32>();
    const {
        assert!(offset_of!(Table, table) == WORD);
        assert!(size_of::<Row>() == ROW_WORDS * WORD);
        assert!(offset_of!(Row, dwState) == 0 && MIB_TCP_STATE_LISTEN as u32 == LISTEN);
        assert!(offset_of!(Row, dwLocalAddr) == WORD);
        assert!(offset_of!(Row, dwLocalPort) == 2 * WORD);
        assert!(offset_of!(Row, dwOwningPid) == 5 * WORD);
    }
    let mut table = vec![0u32; 1024];
    // Listeners may change between queries. Bound retries and allocation.
    for _ in 0..4 {
        let capacity = size_of_val(table.as_slice()) as u32;
        let mut bytes = capacity;
        // SAFETY: the Vec provides a DWORD-aligned writable buffer of exactly
        // capacity bytes and both pointers remain valid throughout this call.
        let status = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut bytes,
                0,
                u32::from(AF_INET),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match status {
            NO_ERROR if bytes <= capacity => {
                return table_owns_pair(&table[..bytes as usize / WORD], pid, hook, bus);
            }
            ERROR_INSUFFICIENT_BUFFER if bytes > capacity && bytes <= 4 * 1024 * 1024 => {
                table.resize((bytes as usize).div_ceil(WORD), 0);
            }
            _ => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const PID: u32 = 1234;
    const HOOK: u16 = 23333;
    const BUS: u16 = 8181;
    const LOOPBACK: u32 = u32::from_ne_bytes([127, 0, 0, 1]);

    fn listener(port: u16, owner: u32) -> [u32; ROW_WORDS] {
        [LISTEN, LOOPBACK, u32::from(port.to_be()), 0, 0, owner]
    }

    fn pair() -> Vec<u32> {
        let mut words = vec![2];
        words.extend(listener(HOOK, PID));
        words.extend(listener(BUS, PID));
        words
    }

    #[test]
    fn network_order_ports_and_addresses_are_required() {
        let mut table = pair();
        table[0] += 1;
        table.extend(listener(8080, PID + 1));
        table[3] |= 0xabcd_0000;
        assert!(table_owns_pair(&table, PID, HOOK, BUS));
        assert!(!table_owns_pair(&table, PID, HOOK.swap_bytes(), BUS));
        assert!(!table_owns_pair(&table, PID + 1, HOOK, BUS));
        table[2] = LOOPBACK.swap_bytes();
        assert!(!table_owns_pair(&table, PID, HOOK, BUS));
    }

    #[test]
    fn incomplete_or_invalid_listener_tables_do_not_prove_ownership() {
        let mut table = pair();
        for len in 0..table.len() {
            assert!(!table_owns_pair(&table[..len], PID, HOOK, BUS));
        }
        assert!(!table_owns_pair(&table, PID, HOOK, HOOK));
        table[0] = u32::MAX;
        assert!(!table_owns_pair(&table, PID, HOOK, BUS));
        table[0] = 1;
        assert!(!table_owns_pair(&table, PID, HOOK, BUS));
        table[0] = 2;
        table[1] = 5; // ESTABLISHED
        assert!(!table_owns_pair(&table, PID, HOOK, BUS));
    }

    #[test]
    fn neither_port_may_have_a_wildcard_or_another_owner() {
        for port in [HOOK, BUS] {
            for (address, owner) in [(0, PID), (0, PID + 1), (LOOPBACK, PID + 1)] {
                let mut table = pair();
                let mut conflict = listener(port, owner);
                conflict[1] = address;
                table[0] += 1;
                table.extend(conflict);
                assert!(!table_owns_pair(&table, PID, HOOK, BUS));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn verifies_two_real_loopback_listeners_owned_by_this_test() {
        use std::net::{Ipv4Addr, TcpListener};
        let a = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let b = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let hook = a.local_addr().unwrap().port();
        let bus = b.local_addr().unwrap().port();
        let pid = std::process::id();
        assert!(owns_pair(pid, hook, bus));
        assert!(!owns_pair(pid.wrapping_add(1), hook, bus));
    }
}
