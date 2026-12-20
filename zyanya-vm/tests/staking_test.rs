use zyanya_vm::{Compiler, MockStateBackend, OpCode, VM};

const ADDR: [u8; 32] = [0x5au8; 32];
// Full-width values: on chain the caller is the first 8 bytes of a hash.
const OWNER: u64 = 0xF1E2_D3C4_B5A6_9788;
const ATTACKER: u64 = 0xA1B2_C3D4_E5F6_0718;

fn call(state: &mut MockStateBackend, caller: u64, entry_point: u64, params: &[u64]) -> u64 {
    let bytecode = Compiler::compile(include_str!("../../staking.zcl")).expect("staking compilation failed");
    let opcodes = OpCode::deserialize_slice(&bytecode).expect("opcode deserialization failed");
    let mut vm = VM::new(100_000);
    vm.caller = caller;
    for p in params.iter().rev() {
        vm.stack.push(*p).unwrap();
    }
    vm.stack.push(entry_point).unwrap();
    vm.execute_stateful(&opcodes, &ADDR, state).expect("staking call failed").return_value.unwrap_or(0)
}

#[test]
fn only_the_owner_can_deposit_rewards() {
    let mut state = MockStateBackend::new();

    // Before init nobody can deposit, not even the unknown caller 0.
    assert_eq!(call(&mut state, 0, 3, &[500]), 0);
    assert_eq!(call(&mut state, ATTACKER, 3, &[500]), 0);
    assert_eq!(call(&mut state, 0, 0, &[]), 0, "caller 0 must not become the owner");

    assert_eq!(call(&mut state, OWNER, 0, &[]), 1);
    assert_eq!(call(&mut state, ATTACKER, 3, &[1_000_000]), 0);
    assert_eq!(call(&mut state, ATTACKER, 7, &[]), 0, "a forged deposit must not change totalRewards");

    assert_eq!(call(&mut state, OWNER, 3, &[500]), 500);
    assert_eq!(call(&mut state, OWNER, 7, &[]), 500);
}

#[test]
fn init_runs_once() {
    let mut state = MockStateBackend::new();
    assert_eq!(call(&mut state, OWNER, 0, &[]), 1);
    assert_eq!(call(&mut state, OWNER, 3, &[500]), 500);

    assert_eq!(call(&mut state, ATTACKER, 0, &[]), 0, "a second init must not reset the pool or take ownership");
    assert_eq!(call(&mut state, ATTACKER, 3, &[1]), 0);
    assert_eq!(call(&mut state, OWNER, 7, &[]), 500);
}

#[test]
fn owner_rewards_reach_a_staker() {
    let mut state = MockStateBackend::new();
    let staker = 7u64;
    assert_eq!(call(&mut state, OWNER, 0, &[]), 1);
    assert_eq!(call(&mut state, staker, 1, &[staker, 100]), 100);
    assert_eq!(call(&mut state, OWNER, 3, &[50]), 50);
    assert_eq!(call(&mut state, staker, 4, &[staker]), 50);
    assert_eq!(call(&mut state, staker, 4, &[staker]), 0, "rewards must not be claimed twice");
}
