mod cpp;
mod rust;

pub use cpp::cpp_parts;
pub use rust::rust_parts;

use std::fmt::Write;

use narcoleptic_ecs::{ComponentInfo, Registry};

use crate::core::Op;

pub const RUST_KIT: &str = include_str!("../../kits/narcoleptic.rs");
pub const CPP_KIT: &str = include_str!("../../kits/narcoleptic.hpp");
pub const CPP_RUNTIME: &str = include_str!("../../kits/runtime.cpp");

pub fn numbers(line: impl Fn(&str, usize) -> String) -> String {
    let mut text = String::new();
    for (number, op) in Op::ALL.iter().enumerate() {
        let name = op.name().replace('.', "_").to_uppercase();
        let _ = writeln!(text, "{}", line(&name, number));
    }
    text
}

pub fn rust_numbers() -> String {
    numbers(|name, number| format!("pub const {name}: u32 = {number};"))
}

pub fn cpp_numbers() -> String {
    let numbers = numbers(|name, number| format!("inline constexpr uint32_t {name} = {number};"));
    format!("#pragma once\n\nnamespace narcoleptic::op {{\n{numbers}}}\n")
}

fn sorted(registry: &Registry) -> Vec<&ComponentInfo> {
    registry.iter().collect()
}
