use std::{
    fs::{File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
    time::Duration,
};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const BTN_TOUCH: u16 = 0x14a;
const INPUT_PROP_DIRECT: u16 = 0x01;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;

const UI_SET_EVBIT: libc::c_ulong = iow(100, 4);
const UI_SET_KEYBIT: libc::c_ulong = iow(101, 4);
const UI_SET_PROPBIT: libc::c_ulong = iow(102, 4);
const UI_SET_ABSBIT: libc::c_ulong = iow(103, 4);
const UI_DEV_CREATE: libc::c_ulong = ioc(1);
const UI_DEV_DESTROY: libc::c_ulong = ioc(2);

const fn ioc(nr: u8) -> libc::c_ulong {
    ((b'U' as libc::c_ulong) << 8) | nr as libc::c_ulong
}

const fn iow(nr: u8, size: usize) -> libc::c_ulong {
    (1 << 30)
        | ((size as libc::c_ulong) << 16)
        | ((b'U' as libc::c_ulong) << 8)
        | nr as libc::c_ulong
}

struct Touchscreen {
    file: File,
}

impl Touchscreen {
    fn open(name: &str, width: i32, height: i32) -> anyhow::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .map_err(|error| anyhow::anyhow!("/dev/uinput: {error}"))?;
        for event in [EV_KEY, EV_ABS, EV_SYN] {
            ioctl_with(&file, UI_SET_EVBIT, event as libc::c_int)?;
        }
        ioctl_with(&file, UI_SET_KEYBIT, BTN_TOUCH as libc::c_int)?;
        ioctl_with(&file, UI_SET_PROPBIT, INPUT_PROP_DIRECT as libc::c_int)?;
        for axis in [
            ABS_X,
            ABS_Y,
            ABS_MT_SLOT,
            ABS_MT_POSITION_X,
            ABS_MT_POSITION_Y,
            ABS_MT_TRACKING_ID,
        ] {
            ioctl_with(&file, UI_SET_ABSBIT, axis as libc::c_int)?;
        }

        let mut device: libc::uinput_user_dev = unsafe { std::mem::zeroed() };
        let bytes = name.as_bytes();
        let length = bytes.len().min(device.name.len() - 1);
        for (target, source) in device.name.iter_mut().zip(&bytes[..length]) {
            *target = *source as libc::c_char;
        }
        for axis in [ABS_X, ABS_Y, ABS_MT_POSITION_X, ABS_MT_POSITION_Y] {
            device.absmin[axis as usize] = 0;
            device.absmax[axis as usize] = if matches!(axis, ABS_X | ABS_MT_POSITION_X) {
                width - 1
            } else {
                height - 1
            };
        }
        device.absmax[ABS_MT_SLOT as usize] = 9;
        device.absmax[ABS_MT_TRACKING_ID as usize] = 65535;
        let setup = unsafe {
            std::slice::from_raw_parts(
                &device as *const libc::uinput_user_dev as *const u8,
                std::mem::size_of::<libc::uinput_user_dev>(),
            )
        };
        let mut file = file;
        file.write_all(setup)?;
        ioctl(&file, UI_DEV_CREATE)?;
        Ok(Self { file })
    }

    fn event(&mut self, kind: u16, code: u16, value: i32) -> anyhow::Result<()> {
        let event = libc::input_event {
            time: libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            },
            type_: kind,
            code,
            value,
        };
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &event as *const libc::input_event as *const u8,
                std::mem::size_of::<libc::input_event>(),
            )
        };
        self.file.write_all(bytes)?;
        Ok(())
    }

    fn sync(&mut self) -> anyhow::Result<()> {
        self.event(EV_SYN, SYN_REPORT, 0)
    }

    fn down(&mut self, x: i32, y: i32) -> anyhow::Result<()> {
        self.event(EV_ABS, ABS_MT_SLOT, 0)?;
        self.event(EV_ABS, ABS_MT_TRACKING_ID, 1)?;
        self.event(EV_ABS, ABS_MT_POSITION_X, x)?;
        self.event(EV_ABS, ABS_MT_POSITION_Y, y)?;
        self.event(EV_ABS, ABS_X, x)?;
        self.event(EV_ABS, ABS_Y, y)?;
        self.event(EV_KEY, BTN_TOUCH, 1)?;
        self.sync()
    }

    fn motion(&mut self, x: i32, y: i32) -> anyhow::Result<()> {
        self.event(EV_ABS, ABS_MT_POSITION_X, x)?;
        self.event(EV_ABS, ABS_MT_POSITION_Y, y)?;
        self.event(EV_ABS, ABS_X, x)?;
        self.event(EV_ABS, ABS_Y, y)?;
        self.sync()
    }

    fn up(&mut self) -> anyhow::Result<()> {
        self.event(EV_KEY, BTN_TOUCH, 0)?;
        self.event(EV_ABS, ABS_MT_TRACKING_ID, -1)?;
        self.sync()
    }
}

impl Drop for Touchscreen {
    fn drop(&mut self) {
        let _ = ioctl(&self.file, UI_DEV_DESTROY);
    }
}

fn ioctl_with(file: &File, request: libc::c_ulong, value: libc::c_int) -> anyhow::Result<()> {
    if unsafe { libc::ioctl(file.as_raw_fd(), request, value) } < 0 {
        anyhow::bail!("ioctl {request:#x}: {}", std::io::Error::last_os_error());
    }
    Ok(())
}

fn ioctl(file: &File, request: libc::c_ulong) -> anyhow::Result<()> {
    if unsafe { libc::ioctl(file.as_raw_fd(), request) } < 0 {
        anyhow::bail!("ioctl {request:#x}: {}", std::io::Error::last_os_error());
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let mut width = 1280;
    let mut height = 800;
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    while args.first().is_some_and(|arg| arg.starts_with("--")) {
        let flag = args.remove(0);
        let value = args
            .first()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("{flag} needs a value"))?;
        args.remove(0);
        match flag.as_str() {
            "--width" => width = value.parse()?,
            "--height" => height = value.parse()?,
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    let Some(command) = args.first().map(String::as_str) else {
        anyhow::bail!(
            "usage: uinput-touch [--width N --height N] tap X Y | swipe X1 Y1 X2 Y2 [MS]"
        );
    };
    let number = |index: usize| -> anyhow::Result<i32> {
        args.get(index)
            .ok_or_else(|| anyhow::anyhow!("missing coordinate"))?
            .parse()
            .map_err(Into::into)
    };
    let mut touchscreen = Touchscreen::open("nekoland virtual touchscreen", width, height)?;
    std::thread::sleep(Duration::from_millis(200));
    match command {
        "tap" => {
            let (x, y) = (number(1)?, number(2)?);
            touchscreen.down(x, y)?;
            std::thread::sleep(Duration::from_millis(60));
            touchscreen.up()?;
        }
        "swipe" => {
            let (x1, y1, x2, y2) = (number(1)?, number(2)?, number(3)?, number(4)?);
            let duration = args
                .get(5)
                .map(|value| value.parse::<u64>())
                .transpose()?
                .unwrap_or(250);
            touchscreen.down(x1, y1)?;
            for step in 1..=20 {
                let progress = step as f64 / 20.0;
                let x = x1 + ((x2 - x1) as f64 * progress) as i32;
                let y = y1 + ((y2 - y1) as f64 * progress) as i32;
                std::thread::sleep(Duration::from_millis(duration / 20));
                touchscreen.motion(x, y)?;
            }
            touchscreen.up()?;
        }
        other => anyhow::bail!("unknown command {other}"),
    }
    std::thread::sleep(Duration::from_millis(100));
    Ok(())
}
