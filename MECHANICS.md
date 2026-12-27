# OpenTempo — Decompiled Mechanics, Addresses & Protocol Sheet

All constants, addresses, formulas, and protocol rules below were extracted directly from `/Applications/EDIFIER TempoHub.app/Contents/MacOS/EDIFIER TempoHub` (arm64 Mach-O PyInstaller bootloader + embedded Python 3.9 archive `PYZ-00.pyz`) and its bundled `resource/json/` assets.

---

## 1. Native Mach-O Binary & PyInstaller Archive Layout

Target binary: `/Applications/EDIFIER TempoHub.app/Contents/MacOS/EDIFIER TempoHub` (Mach-O arm64, 64-bit, stripped)

| Section / Structure | Address / Offset | Size / Value | Notes |
|---|---|---|---|
| `__TEXT,__text` (entry point) | `0x1000023b4` | `0x6e58` bytes | PyInstaller bootloader (`entryoff = 9140`) |
| `__TEXT,__stubs` | `0x10000920c` | `0x534` bytes | Imported Mach-O stubs (`Carbon`, `CoreFoundation`, `libz`, `libSystem`) |
| `__TEXT,__cstring` | `0x100009ce2` | `0x215c` bytes | Bootloader strings (`[LOADER]`, AppleEvent handlers, `pyi-contents-directory`) |
| `__DATA,__data` | `0x100010378` | `0x44` bytes | Bootloader runtime state |
| PyInstaller CArchive `pkg_start` | file `0x000169d8` | `34,474,597` bytes | Embedded CArchive (`pyver = 309`, `pylib = Python3`) |
| PyInstaller CArchive `MEI` cookie | file `0x020f73e5` | `88` bytes | Magic `MEI\014\013\012\013\016`, `toc_pos = 34,473,693` |
| `PYZ-00.pyz` Python archive | inside CArchive | `34,448,734` bytes | `6,595` compiled Python 3.9 `.pyc` modules (all Edifier logic lives here) |

---

## 2. USB HID Discovery & Product Catalog

Sources:
- `driver/usb_discovery.py` (`EP0_PIDS`, `_PRIVATE_HID_PAGES`, `discover_usb` L108)
- `interface/devices/edifier_device.py` (`ECDevice.__init__`)
- `driver/edifier_driver.py` (module constants, `MAX_SEND_LENGTH`, `MAX_READ_LENGTH`)
- `resource/json/product_list.json` (AES-CBC decrypted via `interface/internet/request.py:decrypt_product_data` L71)

- **Vendor ID (VID)**: `0x2D99` (`11673`)
- **Private HID Usage Pages**: `0xFF14` (`65300`) primary, `0xFF00` (`65280`) fallback
- **EP0 Control PID**: `0xE134` (`57652`)
- **HID Report Sizes**: `MAX_SEND_LENGTH = 64` bytes, `MAX_READ_LENGTH = 64` bytes
- **Time Calibration Window**: `TIME_CALIBRATION_SEND_WINDOW_SECONDS = 0.05` s

| Product Name | VID | PID (Hex) | PID (Dec) | HeadsetType | Chip Scheme |
|---|---|---|---|---|---|
| Halo Soundbar | `0x2D99` | `0xA063` | 41059 | 5 (Speaker) | JL |
| Halo Space | `0x2D99` | `0xE048` | 57416 | 6 (Headset) | BES |
| Halo Space Dongle | `0x2D99` | `0xE049` | 57417 | 9 (Dongle) | BES |
| M30 Plus | `0x2D99` | `0xA074` | 41076 | 5 (Speaker) | JL |
| QS30 | `0x2D99` | `0xA082` | 41090 | 5 (Speaker) | JL |
| M30SW | `0x2D99` | `0xA061` | 41057 | 5 (Speaker) | JL |
| Halo Soundbar Max | `0x2D99` | `0xA073` | 41075 | 5 (Speaker) | — |
| Halo 2.0 SE | `0x2D99` | `0xA090` | 41104 | 5 (Speaker) | — |
| Evo Space | `0x2D99` | `0xE057` | 57431 | 6 (Headset) | BES |
| QR30 | `0x2D99` | `0xA101` | 41217 | 5 (Speaker) | — |

---

## 3. Wire Packet Framing, Checksum & Encryption

Sources:
- `driver/edifier_driver.py:ECDriver.edifier_set_report` (L587–627)
- `driver/common.py:CmdReport.__init__` (L38–89), `add_len` (L132), `add_crc` (L141), `encrypt` (L154), `decrypt`
- `driver/XteaCrypto.py:XteaCrypto` (L80–94)

### Outbound Frame (`ECDriver.edifier_set_report`)
```
[0x2E, 0xAA, DEV_TYPE, CMD_INDEX, LEN_HI, LEN_LO, ...PAYLOAD..., CRC]
```
- `COMMON = 0x2E` (46), `HEADER = 0xAA` (170)
- `DEV_TYPE = DEVICE_TYPE_TRANS_MAP[index // 256]`: `0 -> 0xEC` (236), `1 -> 0xED` (237)
- `CMD_INDEX = index & 0xFF`
- `add_len(length) = [(length >> 8) & 0xFF, length & 0xFF]`
- `add_crc(buffer)`: appends `(sum(buffer[1:])) & 0xFF` (all bytes after `0x2E`)
- Payload is encrypted unless `index == CommandIndexType.CM_65` (`0x65`). Padded with `0x00` to `64` bytes.

### Inbound Frame (`CmdReport.__init__`)
```
[0x2F | 0x55, 0xBB, CODE, CMD_INDEX, LEN_HI, LEN_LO, ...PAYLOAD..., CRC]
```
- Byte 0 accepted when `== 47 (0x2F)` or `== 85 (0x55)`
- `length = (data[4] << 8) + data[5]`
- Payload decrypted unless `index == base_index` (`0x65`)
- `crc = data[length + 6]` when `length <= 57`, else `0`

### Encryption Modes (`driver/common.py:encrypt` L154–166)
From `CM_65` base info response (`payload[1]`):
- `0x00`: Plaintext
- `0x10` (16): `[b ^ 0xA5 for b in payload]` (`165`)
- `0x30` (48): `[(!b) & 0xFF for b in payload]` (Python `~b`)
- `0x31` (49): 32-round big-endian XTEA (`XTEA_DELTA = 0x9E3779B9`, `struct.pack('!2I', v0, v1)`)

---

## 4. Command Index & Payload Rules

Sources: `driver/edifier_driver.py:CommandIndexType`, `interface/client/ec_splice.py`, `interface/client/ec_parse.py`, `resource/json/source/Command.json`

| Feature | Query / Set | Exact Payload Encoding |
|---|---|---|
| Base Info | `0x65` | Reply: `[version, encryption_mode, max_len_hi, max_len_lo]` (`ec_parse.py` L22) |
| Capabilities (`D8Bean`) | `0xD8` | 23–32 byte capability bitmap (`interface/client/ec_brean.py:D8Bean.set_payload` L604–735): B0 `& 0x0F` = ANC, B1 = battery, B10 = power off, B13 = `EQ.json` table index, B17 bit 4 = prompt level / bit 5 = factory reset / bit 6 = sound scene mode, B19 bit 0 = input source / bit 1 = volume / bit 7 = ambient light, B22 bit 1 = light effect, B25 bit 1 = bass |
| Volume | `0x66` / `0x67` | Query reply: `[max_vol, cur_vol]` (`ec_parse.py` L129); Set: `[volume]` |
| Battery | `0xD0` | Query reply: `[percent]` (`driver/edifier_driver.py:battery_query` -> `CM_D0`) |
| ANC | `0xCC` / `0xC1` | Query reply: `[anc_index, rr, (optional db)]`; Set: `[anc_index, rr]` (+ optional `db`) using `NoiseReduction.json[anc_index]` (`SoundHomeModel.update_anc` L130–138) |
| Sound Scene Mode | `0x08` / `0x09` | Query reply: `[rr, scene_index]` (`ec_parse.py` L442); Set: `[rr, scene_index]` using `SoundModes.json[scene_index]` (`SoundHomeModel.set_scene_selected` L171–173) |
| EQ Preset | `0xD5` / `0xC4` | `[preset_index]` using `EQ.json[D8Bean.eq]` (`SoundHomeModel.set_eq_selected` L176) |
| Custom EQ | `0x43` / `0x44` / `0x45` | `[eq_type, count, ...bands..., ts_be32, name_utf8]`; if `eq_type in (2, 3, 7, 16, 18)` each band is 4 bytes `[idx, freq_hi, freq_lo, gain]`, else 6 bytes `[idx, filter, freq_hi, freq_lo, gain, Q]` (`ec_parse.py` L324–353, `ec_splice.py` L439–474) |
| Bass Adjust | `0xBE` / `0xBF` | `bass_query` (`CM_BE`) / `bass_set` (`CM_BF`) |
| Ambient Light | `0x6A` / `0x6B` / `0x72` | `[light_array_index, light_index, R, G, B, brightness, speed, mode]` (`ec_splice.py` L83–99) |
| Light Auto-Off | `0x69` / `0x70` | `0 = off`, `1 = 5 min`, `2 = 10 min` (`product_support_ec_config.py`) |
| Input Source | `0x62` | `[source_index]` |
| Auto Shutdown | `0xD3` / `0xD1` / `0xD2` | Query `CM_D3`; Set `CM_D1`: `[(minutes >> 8) & 0xFF, minutes & 0xFF]`; Cancel `CM_D2` (`ec_splice.py` L210) |
| Idle Power-Off | `0xD7` / `0xD6` | Query `CM_D7` / Set `CM_D6` (`driver/edifier_driver.py`) |
| Prompt Tone | `0x05` / `0x06`, `0x86` / `0x87` | Level: `[level]`; Toggles: `[index, PX, PV]` |
| Controls | `0xF0` / `0xF1` | `[comb_func_num, one_func_num, two_func_num]` |
| Firmware / MAC / Name | `0xC6` / `0xC8` / `0xC9` / `0xCA` | Octets joined by `.`; 6-byte hex MAC; UTF-8 name |
| Power Off / Factory Reset | `0xCE` / `0x07` | Empty payload |

### Live Hardware Verification (`EDIFIER ES850NB`, VID `0x2D99`, PID `0xE081`)
- `CM_65`: `02 10 00 FF` (Protocol v2, `XOR 0xA5` encryption, max len 255)
- `CM_D8`: `0E 00 01 00 01 01 00 00 00 00 01 01 00 2A 01 00 1F 70 00 00 08 00 00` (ANC enabled, Sound Scene enabled, `EQ.json` table `0x2A`, Lighting disabled, Prompt level enabled, Power Off & Factory Reset enabled)
- `CM_CC`: `10 05` (`NoiseReduction.json[0x10]`: High ANC / Medium ANC / Wind Reduction / Ambient Sound / ANC Off)
- `CM_08`: `00 08` (`SoundModes.json[0x08]`: Music / Spatial Audio)
- `CM_D5`: `00` (`EQ.json[0x2A]`: Classic / Deep Bass / Rock / Audiophile)

### Bluetooth Low Energy (ConneX) Transport
- GATT Service template: `4809xxxx-1a48-11e9-ab14-d663bd873d93`
- Notify characteristic (RX): `48090001-1a48-11e9-ab14-d663bd873d93`
- Write characteristic (TX): `48090002-1a48-11e9-ab14-d663bd873d93`
- Framing: `[0xAA, 0xEC, CMD, LEN_HI, LEN_LO, ...PAYLOAD..., CRC]` (identical to USB HID without the leading `0x2E` report ID)

---

## 5. Exact Decompiled Parametric EQ Biquad Formulas

Source: `app/utils/customEQFilter.py` (disassembled bytecode lines 25–208)

Let $T = 1 / f_s$, $\omega_c = 2\pi f$, $\omega_p = \frac{2}{T}\tan\!\left(\frac{\omega_c T}{2}\right)$, and $v_1 = \frac{\omega_p T}{2} = \tan\!\left(\frac{\pi f}{f_s}\right)$.

### `find_normalized_freq(dBgain, Q, target_dB, bass)` (`customEQFilter.py` L25–49)
- $A = 10^{\text{dBgain}/40}$, $L = 10^{\text{target\_dB}/20}$, $C = \sqrt{A} / Q$
- $\text{slope} = 12$ if $\text{dBgain} \ge 0$ else $-12$; $r = 2^{\text{dBgain}/(2 \cdot \text{slope})}$
- Root-finds $f(x) = H^2(x) - L^2 = 0$ via bisection (`tol = 1e-6`, `max_iter = 1000`) on $[1/r, 1]$ (bass) or $[1, r]$ (treble), where:
  - $\text{num}(x) = (1 - A x^2)^2 + (C x)^2$, $\text{den}(x) = (A - x^2)^2 + (C x)^2$
  - $H^2_{\text{bass}}(x) = A^2 \cdot \text{den}(x) / \text{num}(x)$, $H^2_{\text{treble}}(x) = A^2 \cdot \text{num}(x) / \text{den}(x)$

### `PeakNotch.design` (`customEQFilter.py` L67–94)
- **If $|\text{gain}| \ge 6$ dB**:
  - $F = 10^{(\text{gain} - 3)/20}$ ($\text{gain} \ge 0$) or $10^{(\text{gain} + 3)/20}$ ($\text{gain} < 0$), $K = 10^{\text{gain}/20}$
  - $u = \sqrt{(F^2 - 1)/(K^2 - F^2)}$, $\eta = \sqrt{K} \cdot u \cdot \tan(\pi f / (f_s Q))$, $\omega_0 = 2\pi f / f_s$, $d = 1 + \eta / \sqrt{K}$
  - $b = [(1 + \eta\sqrt{K})/d,\; (-2\cos\omega_0)/d,\; (1 - \eta\sqrt{K})/d]$, $a = [1,\; b_1,\; (1 - \eta/\sqrt{K})/d]$
- **If $|\text{gain}| < 6$ dB**:
  - $K = 10^{\text{gain}/40}$, $v_1 = \tan(\pi f / f_s)$
  - $b = [1 + v_1 K / Q + v_1^2,\; 2(v_1^2 - 1),\; 1 - v_1 K / Q + v_1^2]$
  - $a = [1 + v_1 / (K Q) + v_1^2,\; 2(v_1^2 - 1),\; 1 - v_1 / (K Q) + v_1^2]$, normalized by $a_0$

### `TrebleFilter.design` (`customEQFilter.py` L104–126) & `BassFilter.design` (`customEQFilter.py` L133–154)
- Shelf $Q = 1 / \sqrt{2}$; if $|\text{gain}| > 6$, divide $\omega_p$ by $s_0 = \text{find\_normalized\_freq}(\text{gain}, Q, \text{gain} \mp 3, \text{bass})$
- $K = 10^{\text{gain}/40}$, $v_1 = \omega_p T / 2$, $s_K = \sqrt{K}/Q$:
  - **Bass shelf**:
    - $b = [K(1 + s_K v_1 + K v_1^2),\; 2K(K v_1^2 - 1),\; K(1 - s_K v_1 + K v_1^2)]$
    - $a = [K + s_K v_1 + v_1^2,\; 2(v_1^2 - K),\; K - s_K v_1 + v_1^2]$, normalized by $a_0$
  - **Treble shelf**:
    - $b = [K(K + s_K v_1 + v_1^2),\; 2K(v_1^2 - K),\; K(K - s_K v_1 + v_1^2)]$
    - $a = [1 + s_K v_1 + K v_1^2,\; 2(K v_1^2 - 1),\; 1 - s_K v_1 + K v_1^2]$, normalized by $a_0$

### `LowPass.design` (L163–181) & `HighPass.design` (L190–208)
- Butterworth $Q = \sqrt{2}$, $v_1 = \tan(\pi f / f_s)$:
  - $a = [1 + 2 v_1 / Q + v_1^2,\; 2(v_1^2 - 1),\; 1 - 2 v_1 / Q + v_1^2]$
  - **LowPass**: $b = [v_1^2,\; 2 v_1^2,\; v_1^2] / a_0$
  - **HighPass**: $b = [1,\; -2,\; 1] / a_0$

---

## 6. UI Theme & Layout Tokens

Sources: `app/config/ui_color_config.py`, `app/config/ui_frame_config.py`

- Colors: `#141414` (window/top bar), `#212121` (content), `#22252C` (card), `#1D1E20` (dark card), `#3C3D40` (control), `#F2B375` (selected gold), `#44433F` (selected fill), `#A1E65D` (lime accent), `#FFFFFF` (primary text), `#454648` (unselected border).
- Geometry: sidebar `160 px`, top bar `80 px` (adapted to `64 px` at `1240×780`), corner radii `10 / 8 / 6 / 4 px`.
