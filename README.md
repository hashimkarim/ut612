<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/header-dark.svg"><img src="assets/header-light.svg" width="100%" alt="ut612 — LCR meter over USB, from Rust, C, Python, the command line or MCP"></picture>
</p>

<p>
  <a href="LICENSE"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/badges/license-dark.svg"><img src="assets/badges/license-light.svg" alt="license: MIT"></picture></a>
  <a href="Cargo.toml"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/badges/rust-dark.svg"><img src="assets/badges/rust-light.svg" alt="rust: 1.85 or newer"></picture></a>
  <a href="python/pyproject.toml"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/badges/python-dark.svg"><img src="assets/badges/python-light.svg" alt="python: 3.9 or newer"></picture></a>
  <a href="#checked-on-a-real-meter"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/badges/tested-dark.svg"><img src="assets/badges/tested-light.svg" alt="tested on a real UT612"></picture></a>
</p>

Read a UNI-T UT612 handheld LCR meter from your PC: inductance, capacitance or
resistance, with Q, D, ESR or phase angle and the test frequency.

```console
$ ut612 read
Cs 87.25 µF, ESR 0.65 Ω, 120 Hz
```

One Rust core decodes what the meter sends. Everything else is a thin layer
over it, so a fix lands everywhere.

| To use it from | Go to | You get |
|---|---|---|
| a terminal | [Command line](#command-line) | `ut612` |
| Rust | [Rust](#rust) | crate `ut612` |
| C or C++ | [C](#c) | `libut612_c` and [ut612.h](crates/ut612-c/include/ut612.h) |
| Python | [Python](#python) | package `ut612` |
| an AI agent | [MCP server](#mcp-server) | `ut612-mcp` |
| a live view | [Live view](#live-view) | `ut612-tui`, `ut612-gui` |

## Connect the meter

1. Plug the USB cable into the meter and the PC.
2. Press **USB** on the meter. It sends nothing until then, and forgets the
   setting when it is switched off.

<details>
<summary>It is not found, or access is denied</summary>

The meter is a USB HID device (`10c4:ea80`, a Silicon Labs CP2110), not a serial
port, so there is no `/dev/ttyUSB`. On Linux your user needs read and write
access to its `/dev/hidraw` node. If it has none, this rule in
`/etc/udev/rules.d/70-ut612.rules` should give it after replugging (not tried
yet: the PC used here already allowed it):

```
KERNEL=="hidraw*", ATTRS{idVendor}=="10c4", ATTRS{idProduct}=="ea80", TAG+="uaccess"
```

Other instruments use the same USB ID. If several are connected, choose one with
`--device`; one that does not send UT612 frames gives an error.

</details>

## Use it

Needs Rust 1.85; 1.88 for the MCP server and the TUI; the latest stable for the
GUI. Clone the repository first, except for use as a Rust dependency.

### Command line

```sh
cargo install --path crates/ut612-cli
ut612 read           # one fresh reading; --json for ohms, henries and farads
ut612 watch          # follow the meter until Ctrl-C
ut612 raw            # undecoded frames
```

### Live view

The value, the second value, the mode, and a graph of the last minute, in the
terminal or in a window, the TUI sized to the terminal as the GUI is to its
window. Values come in a pixel font like the meter's display or in the GUI's
smooth typeface: `--font pixel` or `--font smooth`, and `f` in the TUI or the
button in the GUI's title bar switches. The TUI draws the smooth one as
pictures in terminals that show them (kitty's protocol or sixel, as in Ghostty,
kitty, WezTerm), and elsewhere, as in tmux, with Unicode's sextant characters.
Both keep trying when the meter is unplugged or its USB mode is off: before the first reading they show which step is missing, and
after it they grey out the last value.

<p align="center">
  <img src="assets/gui.png" width="400" alt="ut612-gui in the smooth font: Cs 87.28 µF, ESR 0.65 Ω, 120 Hz, AUTO, with a graph of the value settling">
  <img src="assets/gui-pixel.png" width="400" alt="The same in the pixel font">
</p>

```sh
cargo install --path crates/ut612-tui   # q quits, f switches the font
cargo install --path crates/ut612-gui   # gpui: takes some minutes; Wayland only
```

### Rust

```toml
[dependencies]
ut612 = { git = "https://github.com/hashimkarim/ut612" }
```

```rust
let mut meter = ut612::Meter::open()?;
let reading = meter.read()?;
println!("{reading}");                   // Cs 4.700 nF, D 0.012, 1 kHz
if let Some(value) = reading.primary.value {
    // 4.7e-9, with reading.primary.unit == Some(Unit::Farad)
}
```

### C

```sh
cargo build --release -p ut612-c
cc -Icrates/ut612-c/include crates/ut612-c/examples/read.c \
   target/release/libut612_c.a -lpthread -ldl -lm -o read
./read
```

[ut612.h](crates/ut612-c/include/ut612.h) describes every function and error.

### Python

```sh
uvx maturin build --release -m python/Cargo.toml -o target/wheels
pip install target/wheels/ut612-*.whl
```

```python
import ut612
with ut612.Meter() as meter:
    reading = meter.read()
    print(reading)                       # Cs 4.700 nF, D 0.012, 1 kHz
    print(reading.primary.value, reading.primary.unit)   # 4.7e-09 farad
```

Errors: `TimeoutError` (the meter sends nothing), `ut612.Ut612Error` (everything
else).

### MCP server

`ut612-mcp` lets an AI agent read the meter over the Model Context Protocol
(stdio). It has one tool, `read`, which takes 1 to 50 readings in a row. The
agent has to ask you to set the mode and connect the part.

```sh
cargo install --path crates/ut612-mcp
claude mcp add ut612 -- ut612-mcp
```

It opens the meter for each call only, so the CLI keeps working beside it.

## Good to know

- **The meter only sends.** A program cannot change its mode or test frequency,
  but every reading says which ones were used.
- **Let it settle.** While the probes make contact, readings jump between L, C
  and R. It sends five frames a second and repeats a value until it has a new
  one, so a few equal frames alone do not prove it has settled.
- **`read()` is always fresh**, because it drops what arrived earlier: old
  frames queue up while a program holds the meter open without reading.
  `next_reading()` keeps them, for following the meter without gaps.
- **No number, no value.** `value` is empty when the display shows something
  else, such as `OL` with open leads; `state` says what.
- **Special modes.** With `hold`, `relative`, `calibrating` or `sorting` set, a
  reading can be something other than the live value of the part.
- **One digit more.** The meter sometimes sends a digit its display has no room
  for: 0.1894 where it shows 0.189. Readings keep it.

## Checked on a real meter

A mode counts as checked when the numbers in a frame agreed with the display at
that moment. Those frames are in
[tests/recordings](crates/ut612/tests/recordings/readings.txt).

| | Checked | Not checked |
|---|---|---|
| Large value | Ls, Cs, Cp, Rs, DCR | Lp and Rp with a number |
| Small value | D, Q, ESR, θ | Rp with a number |
| Test frequency | 100 Hz, 120 Hz, 1 kHz, 10 kHz, 100 kHz | |
| Units | µF, pF, kΩ, Ω | µH (only its number was compared), nF, mF, mH, H, kH, MΩ |
| Modes | auto LCR, manual C and R, HOLD, `OL` with open leads | manual L, relative, sorting, calibration |

The unchecked ones follow the protocol description. Checked with a 5.5 kΩ
resistor and a 100 µF electrolytic capacitor; no real inductor was measured. The
comparison is with the meter's own display, so it says nothing about the
meter's accuracy. Only tried on Linux.

## Tests

```sh
cargo test --workspace                # no meter needed
pytest python/tests                   # after installing the wheel
UT612=1 pytest python/tests           # with the meter connected, USB mode on
cd crates/ut612-gui && cargo test --test screenshot -- shots   # each view, as PNGs
```

The GUI is its own workspace, so the first line leaves it out. The pictures
above are its screenshot program's, from sample readings.

To add a recording, freeze the display with HOLD (hold ENTER), note it down, and
run `ut612 raw -n 1`.

## Credits

The frame layout is from the "PeakTech 2170 Interface Protocol", for a meter
with the same chipset. Four test frames and the CP2110 setup were learned from
[rusty-UT612](https://github.com/heyalexej/rusty-UT612) (0BSD).
The TUI's smooth font is IBM Plex Sans, under the SIL Open Font License
([crates/ut612-tui/fonts/OFL.txt](crates/ut612-tui/fonts/OFL.txt)).

## License

MIT, see [LICENSE](LICENSE).
