# Aurora

รันโปรแกรมข้ามระบบปฏิบัติการ — **Linux ELF บน Windows** และ **Windows PE (.exe) บน Linux**
พร้อมคำสั่ง **recompile ELF → .exe** ที่รันเดี่ยว ๆ ได้บน Windows

```
aurora-gui                            # หน้าต่าง launcher ไม่มี console (เลือกไฟล์ → Run / Recompile / Settings)
aurora                                # เหมือนกัน (ถ้าดับเบิลคลิก console จะถูกปิดให้)
aurora run ./program args...          # รัน Linux ELF บน Windows (JIT)
aurora compile ./program -o prog.exe  # แปลง ELF เป็น .exe ของ Windows (AOT)
aurora info ./file                    # ดูว่าเป็นไบนารีแบบไหน
aurora run ./app.exe                  # (บน Linux) รันโปรแกรม Windows
```

## สถานะตอนนี้ (Phase 1)

| ความสามารถ | สถานะ |
|---|---|
| Linux x86-64 ELF แบบ static / static-PIE บน Windows | ✅ ใช้งานได้ |
| stdin/stdout/stderr, ไฟล์, โฟลเดอร์, pipe, env, เวลา, random | ✅ |
| Threads (clone + futex → Windows threads + WaitOnAddress) | ✅ JIT ปลอดภัยเมื่อหลาย thread แปลง/เชื่อมโค้ดพร้อมกัน |
| C++/Rust exception unwinding (return address เป็นของ guest จริง) | ✅ |
| ELF → EXE (`compile`) แบบ AOT pre-translate | ✅ |
| Windows PE x86-64 บน Linux (console, static CRT, Rust std) | ✅ (~180 Win32 API) |
| Dynamic ELF (glibc + ld-linux.so) จาก rootfs จริง (Ubuntu 24.04) | ✅ bash, perl, coreutils, grep, sed, tar, dpkg |
| Symlink ใน rootfs (ไม่ต้องใช้สิทธิ์ admin / Developer Mode) | ✅ |
| ติดตั้งแพ็กเกจ Ubuntu (`aurora pkg install`, แก้ dependency + ตรวจ SHA256) | ✅ |
| **Zero setup**: รันครั้งแรกแล้วติดตั้ง Linux userland + ไลบรารีที่โปรแกรมต้องใช้ให้อัตโนมัติ | ✅ |
| Unix socket + ส่ง fd (SCM_RIGHTS), epoll, eventfd, timerfd, memfd + MAP_SHARED | ✅ |
| TCP/UDP (Winsock) | ✅ |
| สร้างโปรเซสลูก: posix_spawn / vfork+execve / wait4, สคริปต์ `#!` | ✅ (`fork()` จริงยังไม่ได้ เช่น bash pipeline, `find -exec`) |
| แอป GUI แบบ Wayland → หน้าต่าง Windows (compositor ในตัว) | ✅ พื้นฐาน (wl_shm, xdg-shell, คีย์บอร์ด/เมาส์) |
| แอป GUI แบบ X11 → หน้าต่าง Windows (**X server ในตัว**, ไม่ต้องติดตั้ง VcXsrv) | ✅ core + XKB + XInput2 + RANDR + XFIXES |
| **OpenGL/GLES บน GPU จริงของ Windows** (EGL + 3,287 ฟังก์ชัน GL ส่งต่อไปที่ไดรเวอร์ผ่าน WGL) | ✅ |
| **Vulkan บน GPU จริง** (629 ฟังก์ชัน ส่งต่อไปที่ `vulkan-1.dll`, surface X11/XCB → Win32) | ✅ vulkaninfo, vkcube |
| เกม 3D จริง: **beaterCore** (Rust/winit/OpenGL) | ✅ ~762 fps เทียบ Windows native ~670–724 fps (ปิด vsync, RTX 5060) |
| signals delivery | ❌ ยังไม่มี (ดู Roadmap) |
| เกม 2D/3D (SDL2/OpenGL/Vulkan) | ❌ เฟสถัดไป |
| Interpreter (สำหรับ CPU ต่างสถาปัตยกรรม เช่น ARM64) | ❌ เฟสถัดไป |

ผลทดสอบล่าสุด: `tests\run-tests.ps1` ผ่านครบ 30/30 บน Windows 11 (รวมโปรแกรมของ Ubuntu 24.04, stress test 64 threads, compositor, network)
ความเร็ว: งาน CPU ล้วน ~53% ของ native; เกมที่ติด GPU (beaterCore) เท่ากับหรือเร็วกว่าเวอร์ชัน Windows native

## สถาปัตยกรรม

```
                Linux ELF (x86-64)
                       │
          ┌────────────▼─────────────┐
          │  loader  (src/win/loader)│  map segment, brk, stack + auxv แบบ kernel Linux
          └────────────┬─────────────┘
                       │ pc
          ┌────────────▼─────────────┐      ┌──────────────────────────────┐
          │  JIT  (src/win/jit.rs)   │─────▶│ code cache (±2 GiB จาก guest) │
          │  x86-64 → x86-64 DBT     │      └──────────────┬───────────────┘
          └────────────▲─────────────┘                     │ รัน native
                       │ block ใหม่ / syscall               │
          ┌────────────┴─────────────┐                     │
          │ asm glue (src/win/rt.rs) │◀────────────────────┘
          │ save/restore + xsave     │
          └────────────┬─────────────┘
                       │
          ┌────────────▼─────────────┐
          │ Linux syscall personality│  read/write/mmap/futex/clone/... → Win32
          │ (src/win/linux/)         │  path: /mnt/c/... ↔ C:\..., /... → rootfs
          └──────────────────────────┘
```

### ทำไมเป็น JIT แบบ x86→x86 (ไม่ใช่ interpreter)

CPU เครื่องเราเป็น x86-64 เหมือนโปรแกรม Linux อยู่แล้ว คำสั่งส่วนใหญ่จึง **คัดลอกไปรันได้ตรง ๆ**
สิ่งที่ต่างกันจริง ๆ ระหว่าง Linux กับ Windows มีแค่ไม่กี่จุด JIT จะเขียนใหม่เฉพาะจุดเหล่านั้น:

| คำสั่งใน guest | ปัญหาบน Windows | JIT แปลงเป็น |
|---|---|---|
| `syscall` | ไปเรียก kernel NT ด้วยเลข syscall ของ Linux | ออกไป Rust → จำลอง syscall ของ Linux |
| `mov rax, fs:[0x28]` (TLS, stack canary, errno) | Windows ไม่ให้ตั้ง FS base | คำนวณ address จาก FS base ที่จำลองไว้ |
| `call` / `jmp` / `jcc` | code ถูกย้ายไปอยู่ code cache | กระโดดเชื่อมระหว่าง block (chaining) แต่ `call` ยัง push **return address ของ guest** → unwinding/backtrace ถูกต้อง |
| `ret`, `jmp rax`, `call [rax]` | ปลายทางรู้ตอนรันเท่านั้น | lookup ผ่าน hash table ด้วยคำสั่งที่ไม่แตะ flags (`lea`/`not`/`jrcxz`) |

เทคนิคสำคัญ:
- **TEB TLS slot 55–63** (`gs:[0x1480+8*i]`) เป็น "register เสริม" ของแต่ละ thread ใช้เก็บ spill, FS base, next-pc
  โดยไม่ต้องแตะ stack ของ guest (เคารพ red zone 128 byte ของ System V ABI)
- **Code cache วางห่าง guest ไม่เกิน ±2 GiB** เพื่อให้ operand แบบ RIP-relative ใช้ได้โดยไม่ต้องแปลง
- **Memory**: จอง arena ใหญ่แล้ว commit/decommit ทีละหน้า 4 KiB → ได้ semantics ของ `mmap/munmap/mprotect` แบบ Linux
  แม้ Windows จะจองหน่วยละ 64 KiB
- **XSAVE/XRSTOR** ทุกครั้งที่ออกจาก guest → register AVX/SSE ของโปรแกรมไม่ถูกทำลายระหว่าง syscall
- **ปลอดภัยเมื่อมีหลาย thread**: โค้ดที่แปลงแล้วไม่ถูกแก้แบบ non-atomic อีกเลย
  - ทางออกของ block คือ `jmp [slot]` ผ่าน slot 8 byte; การเชื่อม block = store แบบ atomic ครั้งเดียว
  - ถ้ามี thread เดียว หรือคำสั่งอยู่ใน word 8 byte เดียวกัน จะ patch เป็น `jmp rel32` ตรง ๆ ด้วย store atomic เพื่อความเร็ว
  - ตาราง indirect branch เก็บ 1 word ต่อ entry ชี้ไปที่ "checked entry" ของ block ซึ่งตรวจ guest pc เอง
  - ทดสอบด้วย `tests/guest/mt.rs` (64 threads) และ `AURORA_TEST_WIDEN_RACES=1` ที่ขยายช่วง race ให้กว้างขึ้น
    (เวอร์ชันเก่า crash 2/20 ครั้ง เวอร์ชันนี้ 0/20)

### `compile`: ELF → EXE

`aurora compile prog -o prog.exe` จะ
1. โหลด ELF แบบเดียวกับตอนรันจริง (address layout เหมือนกันทุกครั้ง)
2. เดินหาโค้ดทั้งหมดที่ไปถึงได้จาก entry point + ทุก function symbol แล้วแปลงด้วย JIT ล่วงหน้า (AOT)
3. เขียนไฟล์ `.exe` = runtime ของ Aurora + ELF ต้นฉบับ + machine code ที่แปลงแล้ว

ตอนรัน `.exe` จะ map code ที่แปลงไว้กลับไปที่ตำแหน่งเดิม (แก้ import table ให้ตรงกับ ASLR) แล้วเริ่มรันทันที
โค้ดที่หาไม่เจอตอน compile (เช่นถูกเรียกผ่าน function pointer เท่านั้น) จะถูก JIT ตอนรันอัตโนมัติ
ใช้ `--no-aot` ถ้าต้องการแค่ "แพ็ก" เป็น .exe เดียวโดยแปลงตอนรัน

> ข้อจำกัดที่ต้องรู้: นี่คือ *binary translation ล่วงหน้า* ไม่ใช่การ lift เป็น IR แล้ว compile ใหม่ทั้งหมดแบบ LLVM
> (ซึ่งเป็นเป้าหมายระยะยาว — ดู Roadmap) ตอนนี้ AOT ใช้กับ static binary เท่านั้น dynamic binary จะถูกแพ็กแบบ JIT

### Windows PE บน Linux (`src/lin/`)

- loader: map section, base relocation, implicit TLS + TLS callback
- TEB/PEB จริงที่ `gs` (ตั้งผ่าน `arch_prctl(ARCH_SET_GS)`) — โค้ด Windows อ่าน `gs:[0x30]`, `gs:[0x58]` ได้ตามปกติ
- Win32 API เขียนเป็น Rust `extern "win64"` (calling convention ของ Microsoft) แล้วผูกเข้า IAT โดยตรง:
  console, ไฟล์, heap, virtual memory, threads, SRW lock, condition variable, critical section,
  WaitOnAddress, TLS/FLS, env, เวลา, random, NtWriteFile/NtReadFile ฯลฯ
- API ที่ยังไม่มีจะผูกกับ stub ที่บอกชื่อฟังก์ชัน (ตั้ง `AURORA_DEBUG=1` เพื่อดูรายการ, `AURORA_LENIENT=1` เพื่อให้คืน 0 แทนการหยุด)
- path: `Z:\` = root ของ Linux (แบบ Wine), `C:\` = `~/.aurora/drive_c`

## เริ่มใช้งาน

```powershell
cargo build --release
.\target\release\aurora.exe run path\to\linux-program arg1 arg2
.\target\release\aurora.exe compile path\to\linux-program -o program.exe
.\program.exe arg1 arg2
```

สร้าง Linux ELF ไว้ทดสอบโดยไม่ต้องมี Linux หรือ gcc (ใช้แค่ Rust):
```powershell
rustup target add x86_64-unknown-linux-musl
.\tests\build-guests.ps1          # ได้ tests\guest\bin\suite, hello
.\tests\run-tests.ps1             # ทดสอบทั้งหมด
```

สร้าง Aurora ฝั่ง Linux (cross-compile จาก Windows ได้):
```powershell
cargo build --release --target x86_64-unknown-linux-musl --config "target.x86_64-unknown-linux-musl.linker='rust-lld'"
```

> **เคล็ดลับการทดสอบฝั่ง Linux บน Windows:** Aurora ฝั่ง Linux ก็เป็น Linux ELF แบบ static
> จึงรันมันด้วย Aurora ฝั่ง Windows ได้ — `aurora.exe run target\x86_64-unknown-linux-musl\release\aurora run app.exe`
> = Windows → JIT → Linux Aurora → Windows .exe เป็นการทดสอบ PE loader + Win32 shims บนเครื่อง Windows ได้เลย
> (แต่ควรทดสอบบน Linux จริงด้วยเป็นระยะ)

### Linux rootfs

path แบบ absolute ของ Linux ถูก map ดังนี้:

| Linux | Windows |
|---|---|
| `/mnt/c/Users/...` | `C:\Users\...` |
| `/dev/null`, `/dev/urandom`, `/dev/tty` | อุปกรณ์จำลอง |
| `/proc/self/exe` | ไฟล์ ELF ที่กำลังรัน |
| `/อื่น ๆ` | `%USERPROFILE%\.aurora\rootfs\อื่น ๆ` (เปลี่ยนได้ด้วย `--root` หรือ `AURORA_ROOT`) |

#### Zero setup — ไม่ต้องติดตั้งอะไรเอง

แค่ `aurora run เกมหรือโปรแกรม` ครั้งแรก Aurora จะ:
1. ดาวน์โหลด Linux userland (Ubuntu 24.04 base, 30 MB, ตรวจ SHA256) มาไว้ที่ `%USERPROFILE%\.aurora\rootfs` ถ้ายังไม่มี
2. หาไลบรารีที่โปรแกรมต้องใช้: `DT_NEEDED` (ไล่ผ่านไลบรารีที่มากับเกมทาง `RUNPATH/$ORIGIN`) และชื่อไลบรารีที่ฝังอยู่ใน
   binary (ส่วนใหญ่คือสิ่งที่โปรแกรมจะ `dlopen` ทีหลัง เช่น libX11, libGL, libvulkan)
3. แปลงชื่อไลบรารีเป็นแพ็กเกจ Ubuntu ตามกติกาตั้งชื่อของ Debian (+ ตารางข้อยกเว้น) แล้วติดตั้งพร้อม dependency

ทุกอย่าง cache ไว้ที่ `%USERPROFILE%\.aurora\cache` — ครั้งถัดไปเริ่มทันที ปิดได้ด้วย `AURORA_OFFLINE=1`
ตัวอย่าง: เกม beaterCore บน rootfs ว่างเปล่า → ติดตั้ง userland + 52 แพ็กเกจให้เองใน ~13 วินาที (จาก cache)

#### ติดตั้ง Linux userland เอง (ไม่จำเป็นแล้ว)

```powershell
# ดาวน์โหลด Ubuntu base (~30 MB) จาก https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/
.\target\release\aurora.exe rootfs import ubuntu-base-24.04.5-base-amd64.tar.gz
.\target\release\aurora.exe run /bin/bash -c "echo hello; ls -la /"
```

ติดตั้งไลบรารี/โปรแกรมเพิ่มจาก Ubuntu 24.04 (เหมือน apt แบบย่อ — ไม่รัน maintainer scripts):

```powershell
.\target\release\aurora.exe pkg install --dry-run libsdl2-2.0-0   # ดูว่าจะติดตั้งอะไรบ้าง
.\target\release\aurora.exe pkg install libsdl2-2.0-0
```

รับ tarball ได้ทุกแบบ (Ubuntu base, Debian, Alpine minirootfs, `docker export`) สิ่งที่ Windows เก็บตรง ๆ ไม่ได้จะถูกแปลง:
- **symlink** → ไฟล์เล็ก ๆ ที่มี attribute SYSTEM และเนื้อหา `!<symlink>target` (แบบ Cygwin) Aurora resolve เองทุก path
  (`stat`/`lstat`/`readlink`/`symlink` ทำงานตาม semantics ของ Linux) — ไม่ต้องเปิด Developer Mode
- **ชื่อไฟล์ที่มี `:` `*` `?` `"` `<` `>` `|`** หรือชื่อสงวนอย่าง `aux`, `con` → เก็บด้วยอักษร Unicode private-use (U+F000+c แบบ WSL1)
- **hard link** → NTFS hard link, **device node / FIFO** → ข้าม (Aurora จำลอง `/dev` เอง)

### แอป GUI

- **Wayland** (แนะนำ): Aurora มี Wayland compositor ในตัว (`src/win/wayland`) — โปรแกรมเชื่อมต่อที่
  `$XDG_RUNTIME_DIR/wayland-0` แล้วแต่ละหน้าต่างจะกลายเป็นหน้าต่าง Windows จริง (รับคีย์บอร์ด/เมาส์กลับไปเป็น evdev)
  OpenGL ใช้ Mesa llvmpipe (ซอฟต์แวร์) ไปก่อน — `AURORA_WAYLAND_DUMP=frame.png` บันทึกเฟรมล่าสุดไว้ debug ได้
- **X11**: Aurora มี X server ในตัว (`src/win/x11`, `DISPLAY=:0`) — ไม่ต้องติดตั้งอะไร รองรับ core protocol (หน้าต่าง,
  property, atom, GC, PutImage/CopyArea), BIG-REQUESTS, XKEYBOARD (ส่ง keymap ให้ xkbcommon-x11 ได้),
  XInputExtension 2.3, RANDR 1.5, XFIXES, Generic Event — พอสำหรับ winit, Mesa EGL (es2gears) และเกม beaterCore
  ถ้าอยากใช้ X server ภายนอก: `AURORA_ENV_DISPLAY=127.0.0.1:0`
  - ทดสอบแล้วกับ: `xdpyinfo`, `xkbcli-interactive-x11`, `es2gears_x11`, beaterCore
  - `AURORA_FPS=1` พิมพ์จำนวนเฟรมต่อวินาที, `AURORA_X11_DEBUG=1` log ทุก request

### GPU (OpenGL บนการ์ดจอจริง)

`src/win/gpu`: แนวคิด "wrapped libraries" แบบ box64
- Aurora สร้างไลบรารี shim เอง (ELF ที่เขียนขึ้นตอนรัน) แทน `libEGL.so.1`, `libGL.so.1`, `libGLESv2.so.2`,
  `libOpenGL.so.0`, `libGLESv1_CM.so.1` — ทุกฟังก์ชันเป็น stub เล็ก ๆ ที่ trap ออกจาก JIT มาที่ Rust
- EGL ถูก implement ด้วย WGL บนหน้าต่าง Win32 ของ X window นั้น (desktop GL core/compat และ OpenGL ES ผ่าน
  `WGL_EXT_create_context_es2_profile`)
- ทุกการเรียก GL ส่งต่อไปที่ไดรเวอร์ Windows โดยย้าย argument จาก System V ABI → Microsoft x64 ABI ตาม signature
  ของแต่ละฟังก์ชัน (`gl_sigs.txt` สร้างจาก Khronos `gl.xml`) — guest กับ host ใช้ address space เดียวกัน จึงส่ง buffer
  เป็น pointer ได้ตรง ๆ ไม่ต้องคัดลอก
- ปิดได้ด้วย `AURORA_GPU=0` (กลับไปใช้ Mesa llvmpipe), `AURORA_GPU_DEBUG=1` log ทุกการเรียก

**Vulkan** (`src/win/gpu/vk.rs`): shim `libvulkan.so.1` ส่งต่อ 629 ฟังก์ชัน (ตารางจาก `vulkan_core.h`) ไปที่ `vulkan-1.dll`
โครงสร้างข้อมูลของ Vulkan มีขนาดตายตัว จึงส่งต่อได้ตรง ๆ ส่วนที่ต้องแปลง:
- `VK_KHR_xlib_surface` / `VK_KHR_xcb_surface` → `vkCreateWin32SurfaceKHR` บนหน้าต่าง Win32 ของ X window นั้น
- รายชื่อ extension: ซ่อน extension ของ Windows, ตัดที่ไดรเวอร์ไม่มี, ไม่ส่ง layer ต่อ
- callback ที่ชี้ไปโค้ด Linux (`pAllocator`, debug messenger) ไม่ถูกส่งให้ไดรเวอร์
- ยังไม่รองรับ: Wayland surface สำหรับ Vulkan

### เสียง (ALSA → Windows)

`src/win/audio.rs`: shim `libasound.so.2` (มี symbol version `ALSA_0.9`/`ALSA_0.9.0rc4`/`rc8` เหมือนของจริง ไม่งั้น
ld.so ไม่ยอมโหลด) ทำ PCM แบบ playback/interleaved ด้วย `waveOut` ของ Windows — พอสำหรับ cpal (Rust), SDL และเกมส่วนใหญ่
- รองรับ S16_LE / FLOAT_LE, 1–2 channel, 8–192 kHz; poll descriptor เป็น eventfd ที่ "พร้อม" เมื่อ buffer มีที่ว่าง
- ปิดได้ด้วย `AURORA_AUDIO=0`, `AURORA_AUDIO_DEBUG=1` log ทุกการเรียก

### เมาส์ในเกม 3D (mouse look)

- Raw Input ของ Windows → `XI_RawMotion` (การขยับแบบ relative ที่ winit/SDL ใช้หมุนกล้อง)
- `XGrabPointer` แบบ confine → `ClipCursor` (ปล่อยเมื่อสลับหน้าต่าง), cursor ที่ mask ว่าง / XFixes HideCursor → ซ่อน cursor
- `XWarpPointer` / `XIWarpPointer` → `SetCursorPos`

### หน่วยความจำ

anonymous mmap ขนาดใหญ่และ `PROT_NONE` ถูกจองไว้เฉย ๆ แล้ว commit เมื่อถูกแตะครั้งแรก (เหมือน Linux) และ
`madvise(MADV_DONTNEED/MADV_FREE)` คืนหน้าให้ Windows — beaterCore ใช้ RAM ใกล้เคียงเวอร์ชัน Windows native

### กล่องข้อความ (zenity)

โปรแกรม Linux มักแสดง error/คำถามด้วย `zenity` — Aurora ทำ `zenity` เอง (`src/win/dialog.rs`) แสดงเป็น MessageBox ของ
Windows (`--error`/`--warning`/`--info`/`--question`, `--version`) และพิมพ์ข้อความลง stderr ด้วย

### fork() และ IPC ข้าม process

ทุก process ของ Linux คือ process ของ Aurora หนึ่งตัวบน Windows (`src/win/fork.rs`, `src/win/linux/xproc.rs`):
- **fork()**: สร้าง Aurora process ใหม่แบบ suspended, จอง address range เดียวกับ parent ไว้ให้ก่อน แล้วส่ง register,
  layout หน่วยความจำ, fd ทั้งหมด, signal handler, cwd ไปทาง named pipe — หน้าหน่วยความจำถูกอ่านจาก parent
  (`ReadProcessMemory`) ตอนแตะครั้งแรก; parent ที่มีเธรดเดียว (zygote) ได้สำเนาเต็มก่อนลูกเริ่มทำงาน, parent หลายเธรด
  (fork แล้ว exec) รอแค่จนลูก exec/exit — stack ของเธรดที่ fork ถูกคัดลอกก่อนเสมอ
- **execve**: fd ที่ไม่ได้ตั้ง CLOEXEC ตามไปที่โปรแกรมใหม่ และโปรแกรมใหม่ใช้ pid เดิม (เหมือน Linux)
- **fd ข้าม process**: ไฟล์/pipe/console/memfd ใช้ `DuplicateHandle` เข้าอีก process ตรง ๆ; unix socket ใช้ *bridge*
  (pipe ของ Windows 2 เส้น + เธรด pump) ส่งข้อมูล, fd (`SCM_RIGHTS` แบบ recursive), ขอบเขตข้อความ (`SOCK_SEQPACKET`)
  และ pid ผู้ส่ง (`SCM_CREDENTIALS`) — ฝั่งเจ้าของจะเริ่มส่งต่อเมื่ออีกฝั่งอ่าน/poll ครั้งแรก (ลูกที่ fork แล้วปิด socket
  ทันทีจะไม่แย่งข้อมูลของ parent)
- `/dev/shm/*` = memfd (ใช้ข้าม process ได้), memfd seals (`F_ADD_SEALS`), futex แบบ PI และ futex ใน shared memory
- debug: `AURORA_FORK_DEBUG=1`, `AURORA_BRIDGE_DEBUG=1`, `AURORA_STRACE=2` (พิมพ์ตอนเข้า syscall ด้วย — เห็น syscall ที่ค้าง),
  `AURORA_HANG_DEBUG=<วินาที>` (บอกว่าแต่ละเธรดอยู่ตรงไหน: guest block / DLL)

### สถานะ BeamNG.drive (Linux build)

**เล่นได้แล้ว**: เมนู 60 fps, ในแมพ ~140 fps, มีเสียง (FMOD 7.1 → mixdown stereo), เมาส์หมุนกล้องได้
ง่ายสุด: เปิด `aurora.exe` (ไม่ใส่ argument) → เลือก `BinLinux/BeamNG.drive.x64` → ติ๊ก "Chromium/CEF single-process mode" ใน Settings → Run
```
AURORA_CEF_ARGS=1 aurora run BinLinux/BeamNG.drive.x64 --single-process --no-zygote --in-process-gpu --ozone-platform=headless
```
สิ่งที่ทำให้ผ่าน: `NETLINK_ROUTE` (Chromium รอรายการ network interface), hook `cef_initialize` (เปิดรับ switch),
syscall ที่เขียนลง memory read-only ได้ EFAULT แทนการล้ม, fork/IPC ข้าม process, eventfd/memfd/shm ข้าม process ฯลฯ
สิ่งที่แก้ทีหลัง: SQLite (MAP_SHARED เห็น pwrite + write-back), `/proc/meminfo`, `/proc/self/status`,
JIT code cache ไม่บวมเมื่อไม่มีที่ว่างใกล้โค้ด V8, ตาราง indirect branch 1M entries (FPS ×3),
FUTEX_WAKE_OP / CMP_REQUEUE ตาม Linux, raw mouse ด้วย RIDEV_INPUTSINK, ALSA device hint + 8 channel
ยังต้องดู: GPU crash ตอนโหลดแมพ (เกิดเป็นบางครั้ง — 3 รอบล่าสุดไม่เกิด)

### ใช้งานแบบไม่ต้องตั้งค่า

- เลือกไฟล์ ELF หรือ .exe ใน `aurora-gui` แล้วกด Run: Aurora ดูจากตัวโปรแกรมเองว่าต้องการอะไร
  (เช่น โปรแกรมที่ใช้ Chromium/CEF ได้ single-process mode อัตโนมัติ, .exe ของ Windows รันตรงๆ,
  โฟลเดอร์ทำงานเป็นโฟลเดอร์เกมเมื่อไฟล์อยู่ใน `bin*/`)
- ถ้าเกมมีปัญหา launcher จะบอกว่าเกิดอะไรขึ้นเป็นภาษาคน และมีปุ่มเปิด crash log
- **รายงานปัญหาอัตโนมัติ (Discord)**: ตั้ง webhook ใน `%USERPROFILE%\.aurora
eport-webhook.txt`
  (หรือ env `AURORA_REPORT_WEBHOOK`, หรือฝังตอน build ด้วย env `AURORA_REPORT_WEBHOOK`) — ไม่อยู่ใน source code
  ปิดได้ใน Settings, ด้วยไฟล์ `report-off` หรือ `AURORA_REPORT=0`; ปัญหาเดิมส่งไม่เกินชั่วโมงละครั้ง
- **Recompile** (`aurora compile`) ตอนนี้แปลโค้ดของโปรแกรมล่วงหน้าได้ทั้งแบบ static และ dynamic
  (library ยังแปลตอนรัน) — ลดการแปลตอนเริ่มเกมประมาณครึ่งหนึ่ง
- การเรียก OpenGL/Vulkan เรียกไดรเวอร์ตรงจากโค้ดที่แปลแล้ว ไม่ต้องออกจาก JIT (เร็วขึ้นมากในเกมที่เรียก GPU เยอะ)

### เกมอื่นที่ทดสอบแล้ว

- **re3 (GTA III, Linux build)**: OpenGL ผ่าน GLX → WGL, เสียง OpenAL → ALSA, คีย์บอร์ด/เมาส์, เข้าเกมได้ (เมนู 144 fps, ในเกมติด frame limiter 30 fps ของเกมเอง)
- **mcview (Minecraft port, Rust + wgpu)**: Vulkan บน Wayland surface, เสียง cpal → ALSA, ~118 fps
- โปรแกรมที่ build กับ glibc ใหม่กว่า Ubuntu 24.04 (เช่น `GLIBC_2.43`): Aurora อัปเกรด libc6 จาก Ubuntu รุ่นใหม่กว่าให้เอง
  (สำรองของเดิมไว้ที่ `%USERPROFILE%\.auroraackup-libc6-2.39`)

### เมื่อโปรแกรม crash

ทุกกรณี (guest SIGSEGV/SIGABRT, panic ใน Aurora, exception ที่ไม่มีใครจัดการ) จะเขียน
`%USERPROFILE%\.aurora\logs\crash-<เวลา>-<pid>.log` และ `last-crash.log` — มีเหตุผล, register, syscall ล่าสุด
และข้อความสุดท้าย 64 KB ที่โปรแกรมพิมพ์ออก stdout/stderr (ใช้ได้แม้รันจาก .exe ที่ compile แล้วซึ่งไม่มี console)

### วัดประสิทธิภาพ

- `AURORA_FPS=1`: fps, เฟรมที่ช้าที่สุด (หาอาการกระตุก), เวลาใน JIT + จำนวนการเรียก GL/Vulkan และการออกจาก JIT ต่อเฟรม
- `AURORA_MEMSTAT=1`: ทุก 10 วินาที — หน่วยความจำ guest ที่ commit, จำนวน block ของ JIT, heap ของ Aurora เอง
- `tools/fpsprobe`: `opengl32.dll` ตัวกลางสำหรับวัด fps ของเกม OpenGL บน Windows native (ไม่ต้องใช้สิทธิ์ admin)
  วาง `opengl32.dll` ที่บิวด์ได้ + สำเนา `C:\Windows\System32\opengl32.dll` ชื่อ `opengl32_real.dll` ไว้ข้าง .exe ของเกม
  แล้วดู `fpsprobe.log`

### ตัวแปรสภาพแวดล้อม

| ตัวแปร | ความหมาย |
|---|---|
| `AURORA_STRACE=1` / `--strace` | log ทุก syscall ของ Linux |
| `AURORA_DEBUG=1` | dump register เมื่อ crash, บอกเหตุผลเมื่อ AOT ไม่ถูกใช้, รายการ Win32 API ที่ขาด |
| `AURORA_ENV_NAME=value` | ส่ง env `NAME=value` ให้โปรแกรม guest |
| `AURORA_OFFLINE=1` | ไม่ดาวน์โหลด/ติดตั้งอะไรอัตโนมัติ |
| `AURORA_HOME` | โฟลเดอร์ของ Aurora (ค่าเริ่มต้น `%USERPROFILE%\.aurora`: rootfs + cache) |
| `AURORA_LENIENT=1` | (ฝั่ง PE) API ที่ยังไม่มีให้คืน 0 แทนการหยุดโปรแกรม |
| `AURORA_WAYLAND_DEBUG=1` | log ข้อความ Wayland ทุกข้อความ |
| `AURORA_WAYLAND_DUMP=file.png` | บันทึกเฟรมล่าสุดที่ compositor แสดง |
| `AURORA_AUDIO=0` | ปิดเสียง (ไม่ใช้ shim ALSA) |
| `AURORA_MEMSTAT=1` | พิมพ์สถิติหน่วยความจำทุก 10 วินาที |
| `AURORA_FORK_DEBUG=1` / `AURORA_BRIDGE_DEBUG=1` | log ขั้นตอน fork / socket ข้าม process |
| `AURORA_HANG_DEBUG=N` | ทุก N วินาที พิมพ์ว่าเธรดแต่ละตัวอยู่ที่ไหน (หาโปรแกรมค้าง) |
| `AURORA_HANG_STACK=1` | (คู่กับ HANG_DEBUG) ไล่ stack ของ guest หา return address เป็น `lib.so+offset` |
| `AURORA_CHROMIUM_LOG=1` | เปิด log ของ process ลูกของ Chromium/CEF (แทน `--log-severity=disable`) |
| `AURORA_CEF_LOG=1` / `=verbose` | hook `cef_initialize`: เปิด log ของ CEF ฝั่ง browser (chrome_debug.log / stderr) |
| `AURORA_CEF_ARGS=1` | hook `cef_initialize`: ให้ CEF รับ switch จาก command line ของโปรแกรม (เช่น `--single-process`) |
| `AURORA_SELFDEBUG=1` | รัน Aurora ใต้ debugger ในตัว: รายงาน exception ที่ไม่มีใครจัดการ / stack ที่ยังไม่ commit |
| `AURORA_LAZY=0` / `protnone` | (debug) ปิด lazy commit ทั้งหมด / lazy เฉพาะ PROT_NONE |
| `AURORA_PEEK=lib.so:0xADDR` | (คู่กับ HANG_DEBUG) ตาม pointer ของ global object → vtable → method |

## Roadmap

**Phase 2 — แอป CLI ทั่วไป**
- signals จริง (SIGSEGV/SIGINT handler, `rt_sigreturn`), `poll`/`select`/`epoll` ที่รอได้จริง
- เรียก GL/Vulkan จาก JIT ตรง ๆ โดยไม่ต้องออกมาที่ Rust (สำคัญกับเกมที่ draw call เยอะจนติด CPU)
- JIT: shadow stack สำหรับ `ret`, เชื่อม `jcc` ตรงไปที่ block ปลายทาง (งาน CPU ล้วนตอนนี้ ~53%)
- `fork()` จริง (bash pipeline/subshell) — posix_spawn/vfork ใช้ได้แล้ว, DNS (`/etc/resolv.conf` จากค่า Windows), PTY สำหรับ terminal
- `MAP_SHARED`, timezone (`/etc/localtime` จาก timezone ของ Windows), `/proc` (`/proc/self/maps`, `/proc/cpuinfo`)
- ฝั่ง PE: SEH (`RtlUnwindEx`, `__C_specific_handler`) สำหรับ C++ exception / Rust panic=unwind, msvcrt (MinGW)

**Phase 3 — เกม 2D/3D**
แนวทางเดียวกับ box64 ("wrapped libraries"): แทน `libSDL2.so`, `libGL.so`, `libvulkan.so`, `libasound.so`
ด้วย thunk ที่แปลง calling convention System V ↔ Win64 แล้วเรียก `SDL2.dll` / OpenGL (WGL) / Vulkan loader ของ Windows ตรง ๆ
→ ไม่ต้องจำลอง X11/Wayland เกมส่วนใหญ่ที่ใช้ SDL2 จะรันได้ด้วยความเร็วใกล้ native
ฝั่ง PE บน Linux: user32/gdi32 ผ่าน SDL2 และ Direct3D ผ่าน DXVK/VKD3D (แบบ Wine/Proton)

**Phase 4 — ข้ามสถาปัตยกรรม**
- interpreter + JIT สำหรับ ARM64 ELF/PE (Windows on ARM, Raspberry Pi) — ตรงนี้คือที่ interpreter จำเป็นจริง
- AOT แบบ lift เป็น IR (เช่น Cranelift/LLVM) แล้วปรับแต่ง (optimize) ข้าม block

**ปรับปรุง JIT**

- ตรวจจับ self-modifying code (หน้า code read-only + invalidate) — สำหรับโปรแกรมที่มี JIT ของตัวเอง (Java, LuaJIT, browser)
- return-address cache เพื่อลดค่าใช้จ่ายของ `ret`

## แหล่งอ้างอิง

- [box64](https://github.com/ptitSeb/box64) — DynaRec + แนวคิด wrapped libraries สำหรับเกม
- [Wine](https://github.com/wine-mirror/wine) — Win32 API บน Linux, convention `Z:\`
- [WSL](https://learn.microsoft.com/en-us/windows/wsl/) — WSL1 ใช้แนวคิด "Linux syscall personality" บน NT เหมือนกัน (แต่อยู่ใน kernel; Aurora ทำใน user mode)
- [weave](https://github.com/the-libre-project/weave)
- [iced-x86](https://github.com/icedland/iced) — decoder/encoder ที่ JIT ใช้
