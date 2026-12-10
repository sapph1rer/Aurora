# Aurora

**Run Linux programs and games on Windows — no VM, no WSL, no setup.**

Aurora loads a Linux x86-64 ELF straight into a Windows process, translates its code with a
small x86→x86 JIT, and answers its Linux system calls with Win32. Windows, OpenGL and Vulkan go
to your real GPU driver; sound goes to Windows audio. It also runs Windows `.exe` files on Linux,
and can recompile a Linux program into a standalone `.exe`.

[ภาษาไทย / Thai documentation](README.th.md) — the detailed design notes and every environment variable.

```powershell
aurora                                 # launcher window: pick a program, Run
aurora run ./program args...           # run a Linux ELF
aurora compile ./program -o prog.exe   # Linux ELF -> standalone Windows .exe (ahead-of-time)
aurora info ./file                     # what kind of binary is this?
aurora pkg install libsdl2-2.0-0       # add Ubuntu 24.04 packages to Aurora's Linux userland
```

## What runs

| | |
|---|---|
| **BeamNG.drive** (Linux build, Vulkan + CEF/Chromium UI, FMOD) | plays: menus 60 fps, ~85–140 fps in a map |
| **re3** (GTA III, OpenGL + OpenAL) | plays |
| **beaterCore** (Rust, winit + OpenGL) | ~762 fps vs ~700 fps for the native Windows build |
| **wgpu / Vulkan** apps, vkcube, vulkaninfo | run |
| bash, perl, coreutils, grep, sed, tar, dpkg from Ubuntu 24.04 | run |
| **GTA V Xbox 360 recompilation** (gtav-recomp) | boots into gameplay with a controller, ~95 fps |

Performance testing with an Intel Core i5-14400F and an RTX 5060 8GB on Windows 11 .
(i386) programs are in progress.

## Features

- **Zero setup.** The first run downloads an Ubuntu 24.04 base (30 MB, SHA-256 checked) and the
  packages the program needs, found from its `DT_NEEDED` entries and the library names it
  `dlopen`s. Everything is cached under `%USERPROFILE%\.aurora`.
- **Real GPU.** `libGL`/`libEGL`/`libGLES` and `libvulkan` are replaced by shims that forward
  every call (3,287 GL and 629 Vulkan entry points) to the Windows driver. Hot GPU calls go
  straight from translated code to the driver.
- **Built-in display servers.** An X11 server (core protocol, XKB, XInput2, RANDR, XFIXES) and a
  Wayland compositor turn each Linux window into a Win32 window, with raw mouse input for
  mouse-look.
- **Sound.** `libasound` is replaced by a shim that plays through Windows audio (SDL is pointed
  at it by default).
- **Game controllers.** Every controller Windows sees appears as an evdev device
  (`/dev/input/eventN`) shaped like Linux's `xpad` Xbox 360 pad, so SDL, GLFW and others use it
  without mappings: Xbox and XInput pads (with rumble), and DualShock 4 / DualSense / Switch Pro /
  generic HID pads through WinMM, remapped to the Xbox layout. Hot-plug works.
- **Processes and IPC.** `fork` (copy-on-touch from the parent), `execve`, Unix sockets with fd
  passing, memfd/`MAP_SHARED`, eventfd, timerfd, epoll, FIFOs, futexes — enough for Chromium/CEF.
- **Performance overlay.** FPS, frame time, CPU, GPU, RAM, VRAM and renderer in a corner of the
  game window (launcher Settings, or `AURORA_OVERLAY=1` / `=left`).
- **Crash reports in plain words.** A crash writes `%USERPROFILE%\.aurora\logs\last-crash.log`
  with the reason, registers, recent system calls and the program's last output; the launcher
  explains it.
- **Windows .exe on Linux** (`src/lin`): PE loader, TEB/PEB, ~180 Win32 functions for console
  programs and the Rust/MSVC runtime.

## How it works

```
Linux ELF ──▶ loader ──▶ JIT (x86-64 → x86-64) ──▶ translated code runs natively
                              │  syscall / indirect branch / fs: access
                              ▼
                 Linux syscall personality (Rust) ──▶ Win32, Winsock, WGL, Vulkan, audio
```

The guest and the host are both x86-64, so most instructions are copied unchanged. The JIT only
rewrites what differs between the two operating systems: `syscall`, `fs:`-relative TLS accesses
(Windows owns the segment registers), and control flow (blocks are chained with atomic jumps;
`call` still pushes the guest's return address so C++ unwinding works). Code caches sit within
±2 GiB of the guest code so RIP-relative operands keep working. Memory is reserved in large
arenas and committed page by page, which gives Linux `mmap`/`mprotect` semantics on top of
Windows' 64 KiB allocation granularity. Programs that generate code (LuaJIT, V8) are handled by
dropping translations when their pages change.

More in [README.th.md](README.th.md#สถาปัตยกรรม).

## Build

Requires Rust (stable, MSVC toolchain) on Windows 10/11.

```powershell
cargo build --release
.\target\release\aurora.exe run path\to\linux-program
```

Tests (builds small Linux guest programs with only the Rust toolchain):

```powershell
rustup target add x86_64-unknown-linux-musl
.\tests\run-tests.ps1
```

The Linux side (running Windows programs on Linux) cross-compiles from Windows:

```powershell
cargo build --release --target x86_64-unknown-linux-musl --config "target.x86_64-unknown-linux-musl.linker='rust-lld'"
```

## Useful environment variables

| Variable | Effect |
|---|---|
| `AURORA_OVERLAY=1` / `left` | performance overlay (top-right / top-left) |
| `AURORA_FPS=1` | print fps, worst frame and JIT statistics once a second |
| `AURORA_STRACE=1` | log every Linux system call |
| `AURORA_STRACE_ONLY=13,202` | log only those system calls (program keeps full speed) |
| `AURORA_TRACE_CALLS=lib.so:symbol` | log the first call of a library function |
| `AURORA_HANG_DEBUG=10` | every 10 s, show where each thread is (find hangs) |
| `AURORA_PRESENT_LIMIT=0` / `N` | Vulkan presents are capped at twice the monitor's refresh rate; `0` turns that off, `N` caps at N/s |
| `AURORA_SLOWSYS=20` | report system calls that block 20 ms or longer, with the thread, guest stack and who woke it (find stalls) |
| `AURORA_GPU=0` | use Mesa (software) instead of the Windows GPU driver |
| `AURORA_OFFLINE=1` | never download anything |
| `AURORA_ENV_NAME=value` | pass `NAME=value` to the Linux program |

The full list is in [README.th.md](README.th.md#ตัวแปรสภาพแวดล้อม).

## Limitations

- Signals are not delivered yet: programs that rely on their own `SIGSEGV`/real-time signal
  handlers do not work.
- A third-party controller in XInput mode can appear twice (once through XInput, once through
  WinMM).
- x86-64 hosts only. 32-bit (i386) Linux programs: console programs, threads, `fork`, SDL,
  sound (ALSA) and OpenGL (GLX/EGL, through the Windows GPU driver) work; there is no 32-bit
  Vulkan shim yet. 32-bit GL has no persistent buffer mapping, and functions that return driver pointers or
  floats (other than strings, sync objects and buffer mappings) are unavailable.
- `fork()` in a multi-threaded parent shares pages until the child execs.
- Vulkan: Linux-only extensions (external memory fds) are hidden from programs.

## Status

Aurora is a personal project under active development. There is no license file yet, so the
code is all rights reserved until one is added.
