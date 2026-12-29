// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! dumbfuzz: a random fuzzer with no feedback.

pub mod bug_type;
pub mod cli;
pub mod crash_store;
pub mod dict;
pub mod fingerprint;
pub mod forkserver; 
pub mod functions;
pub mod fuzz;
pub mod guided;
pub mod input;
pub mod live;
pub mod minimize;
pub mod mutate;
pub mod process;
pub mod report;
pub mod rng;
pub mod samples;
pub mod shm;
pub mod stop;
pub mod summary;
pub mod symbolize;
pub mod target;
pub mod triage;
pub mod view;


