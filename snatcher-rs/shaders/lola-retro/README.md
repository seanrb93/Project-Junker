# Lola Retro

The CRT filter: https://github.com/zoran123456/lola-retro by Zoki, MIT licence (see `LICENSE`), at commit e004d73.

These files are unchanged copies. The `.glsl` passes are the pack's OpenGL 3.3 port from `kodi/lola-retro/shaders`, and
`mega-drive-genesis.slangp` is from `shaders/lola-retro/systems/curved`, which has the pass chain and the values.
`src/gl_present.rs` runs them, with two savings: the settings are written into the shaders as constants, so that the
compiler can leave out what they don't use, and the beam pass is 2048 wide where the preset says 8192, which changes no
colour of the picture by more than a few of its 255 levels.
