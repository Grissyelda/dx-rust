# inno 0.7.6, modified for DX RUST

This is the crate `inno` 0.7.6 (MIT or Apache-2.0, see the licenses here) by Russell Banks, which reads Inno Setup
installers, with one change: `entry::File` keeps the components a file belongs to (`File::components`), so that the
mod installer can leave out the parts an installer doesn't pick by itself.
