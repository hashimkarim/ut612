# ut612

Readings from a UNI-T UT612 LCR meter over its USB cable, from Rust or the
command line: L, C, R or DCR with Q, D, ESR or phase angle, and the test
frequency.

| Layer | Path | Output |
|---|---|---|
| Rust library | `crates/ut612` | crate `ut612` |
| CLI | `crates/ut612-cli` | binary `ut612` |

## Hookup

1. Plug the cable into the meter and the PC.
2. Press the USB button on the meter. It sends nothing until then, and
   the mode is off again each time the meter is switched on.

The meter is a USB HID device (`10c4:ea80`, a Silicon Labs CP2110), not a
serial port, so there is no `/dev/ttyUSB`. On Linux your user needs read and
write access to its `/dev/hidraw` node. If it has none, this rule in
`/etc/udev/rules.d/70-ut612.rules` should give it after replugging (not tried
yet: the PC used here already allowed it):

```
KERNEL=="hidraw*", ATTRS{idVendor}=="10c4", ATTRS{idProduct}=="ea80", TAG+="uaccess"
```

Other instruments use the same USB ID. If several are connected, choose one
with `--device`; one that does not send UT612 frames gives an error.

## Use

```sh
cargo build --release
target/release/ut612 read                # one fresh reading
target/release/ut612 read --json         # values in ohms, henries and farads
target/release/ut612 watch               # until Ctrl-C, or -n 10
target/release/ut612 raw                 # undecoded frames in hex
```

```rust
let mut meter = ut612::Meter::open()?;
let reading = meter.read()?;
println!("{reading}");                   // Cs 4.700 nF, D 0.012, 1 kHz
if let Some(value) = reading.primary.value {
    // 4.7e-9, with reading.primary.unit == Some(Unit::Farad)
}
```

## Behaviour worth knowing

- The meter only sends. A program cannot change its mode or test frequency, but
  every reading says which ones were used.
- It sends five frames a second and repeats a value until it has a new one.
- `read()` drops everything that arrived earlier, because old frames
  queue up while a program holds the meter open without reading.
  `next_reading()` does not, for following the meter without gaps.
- The meter sometimes sends one digit more than it shows: 0.1894 where the
  display cuts it off at 0.189. Readings have every digit sent.
- After a part is changed, the first readings can still be settling.
- `value` is `None` when the display shows no number, such as `OL` with open
  leads. `state` says what it shows.
- Check `hold`, `relative`, `calibrating` and `sorting` before trusting a value:
  in those modes it can be something other than the live value of the part.

## Checked on a real meter

A mode counts as checked when the numbers in a frame agreed with the display at
that moment. Those frames are in `crates/ut612/tests/recordings/`.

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
cargo test --workspace        # no hardware needed
```

`tests/recorded.rs` decodes the frames recorded from a real meter and compares
them with its display. To add one, freeze the display with HOLD (hold ENTER),
note it down, and run `ut612 raw -n 1`.

## Credits

The frame layout is from the "PeakTech 2170 Interface Protocol", for a meter
with the same chipset. Four test frames and the CP2110 setup were learned from
[rusty-UT612](https://github.com/heyalexej/rusty-UT612) (0BSD).

## License

MIT, see [LICENSE](LICENSE).
