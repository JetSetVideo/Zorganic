//! Hardware/OS abstraction layer. Only macOS exists in Phase 1; every other
//! module talks to the OS exclusively through this tree.

pub mod macos;
