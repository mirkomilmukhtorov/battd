use std::ffi::{c_int, c_void};
use std::os::unix::io::RawFd;
use std::sync::atomic::{AtomicI32, Ordering};

type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFRunLoopRef = *mut c_void;
type CFRunLoopMode = *const c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopTimerRef = *mut c_void;
type CFSocketRef = *mut c_void;
type CFTimeInterval = f64;
type CFAbsoluteTime = f64;
type CFIndex = isize;
type CFOptionFlags = usize;

type IoObject = u32;
type IoConnect = IoObject;
type IoService = IoObject;
type IoNotificationPortRef = *mut c_void;
type NaturalT = u32;

const K_IO_MESSAGE_CAN_SYSTEM_SLEEP: NaturalT = 0xe000_0270;
const K_IO_MESSAGE_SYSTEM_WILL_SLEEP: NaturalT = 0xe000_0280;
const K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON: NaturalT = 0xe000_0300;
const K_CF_SOCKET_READ_CALLBACK: CFOptionFlags = 1;
const K_CF_SOCKET_AUTO_REENABLE_READ: CFOptionFlags = 1;
const FAR_FUTURE_SECS: CFTimeInterval = 315_360_000.0; // 10 years

const SIGINT: c_int = 2;
const SIGTERM: c_int = 15;
const O_NONBLOCK: c_int = 0x0004;
const F_GETFL: c_int = 3;
const F_SETFL: c_int = 4;

#[repr(C)]
struct CFSocketContext {
    version: CFIndex,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

#[repr(C)]
struct CFRunLoopTimerContext {
    version: CFIndex,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

const _: () = assert!(std::mem::size_of::<CFSocketContext>() == 40);
const _: () = assert!(std::mem::size_of::<CFRunLoopTimerContext>() == 40);

type IOPSNotificationCallback = extern "C" fn(context: *mut c_void);
type IOServiceInterestCallback = extern "C" fn(
    refcon: *mut c_void,
    service: IoService,
    message_type: NaturalT,
    message_argument: *mut c_void,
);
type CFSocketCallBack = extern "C" fn(
    s: CFSocketRef,
    callback_type: CFOptionFlags,
    address: *const c_void,
    data: *const c_void,
    info: *mut c_void,
);
type CFRunLoopTimerCallBack = extern "C" fn(timer: CFRunLoopTimerRef, info: *mut c_void);

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    static kCFRunLoopCommonModes: CFRunLoopMode;
    fn CFRelease(cf: CFTypeRef);
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: CFRunLoopRef);
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFRunLoopMode);
    fn CFRunLoopRemoveSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFRunLoopMode);
    fn CFRunLoopAddTimer(rl: CFRunLoopRef, timer: CFRunLoopTimerRef, mode: CFRunLoopMode);
    fn CFRunLoopRemoveTimer(rl: CFRunLoopRef, timer: CFRunLoopTimerRef, mode: CFRunLoopMode);
    fn CFAbsoluteTimeGetCurrent() -> CFAbsoluteTime;
    fn CFRunLoopTimerCreate(
        allocator: CFAllocatorRef,
        fire_date: CFAbsoluteTime,
        interval: CFTimeInterval,
        flags: CFOptionFlags,
        order: CFIndex,
        callout: CFRunLoopTimerCallBack,
        context: *mut CFRunLoopTimerContext,
    ) -> CFRunLoopTimerRef;
    fn CFRunLoopTimerSetNextFireDate(timer: CFRunLoopTimerRef, fire_date: CFAbsoluteTime);
    fn CFRunLoopTimerInvalidate(timer: CFRunLoopTimerRef);
    fn CFSocketCreateWithNative(
        allocator: CFAllocatorRef,
        sock: RawFd,
        call_back_types: CFOptionFlags,
        callout: CFSocketCallBack,
        context: *const CFSocketContext,
    ) -> CFSocketRef;
    fn CFSocketSetSocketFlags(s: CFSocketRef, flags: CFOptionFlags);
    fn CFSocketCreateRunLoopSource(
        allocator: CFAllocatorRef,
        s: CFSocketRef,
        order: CFIndex,
    ) -> CFRunLoopSourceRef;
    fn CFSocketInvalidate(s: CFSocketRef);
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSNotificationCreateRunLoopSource(
        callback: IOPSNotificationCallback,
        context: *mut c_void,
    ) -> CFRunLoopSourceRef;
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        notify_port_ref: *mut IoNotificationPortRef,
        callback: IOServiceInterestCallback,
        notifier: *mut IoObject,
    ) -> IoConnect;
    fn IODeregisterForSystemPower(notifier: *mut IoObject) -> i32;
    fn IOAllowPowerChange(kernel_port: IoConnect, notification_id: isize) -> i32;
    fn IONotificationPortGetRunLoopSource(notify: IoNotificationPortRef) -> CFRunLoopSourceRef;
    fn IONotificationPortDestroy(notify: IoNotificationPortRef);
    fn IOServiceClose(connect: IoConnect) -> i32;
}

extern "C" {
    fn pipe(fds: *mut c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn signal(sig: c_int, handler: extern "C" fn(c_int)) -> usize;
}

static SIGNAL_PIPE_WRITE_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn handle_posix_signal(_sig: c_int) {
    let fd = SIGNAL_PIPE_WRITE_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte: u8 = 1;
        unsafe {
            let _ = write(fd, &byte as *const u8 as *const c_void, 1);
        }
    }
}

pub enum LoopEvent {
    PowerSourceChanged,
    TimerFired,
    WillSleep,
    DidWake,
    SocketReadable,
}

pub trait EventHandler {
    /// Handle an event and return the next adaptive timer interval in seconds
    /// (`None` disables timer wakeups until the next event).
    fn on_event(&mut self, event: LoopEvent) -> Option<u64>;
}

struct LoopState<'a, H: EventHandler> {
    handler: &'a mut H,
    run_loop: CFRunLoopRef,
    timer: CFRunLoopTimerRef,
    root_power_port: IoConnect,
    sig_read_fd: RawFd,
}

impl<'a, H: EventHandler> LoopState<'a, H> {
    fn reschedule_timer(&self, secs: Option<u64>) {
        if self.timer.is_null() {
            return;
        }
        unsafe {
            let next = match secs {
                Some(s) => CFAbsoluteTimeGetCurrent() + (s.max(1) as CFTimeInterval),
                None => CFAbsoluteTimeGetCurrent() + FAR_FUTURE_SECS,
            };
            CFRunLoopTimerSetNextFireDate(self.timer, next);
        }
    }
}

extern "C" fn on_power_source<H: EventHandler>(ctx: *mut c_void) {
    let state = unsafe { &mut *(ctx as *mut LoopState<H>) };
    let next = state.handler.on_event(LoopEvent::PowerSourceChanged);
    state.reschedule_timer(next);
}

extern "C" fn on_timer<H: EventHandler>(_timer: CFRunLoopTimerRef, ctx: *mut c_void) {
    let state = unsafe { &mut *(ctx as *mut LoopState<H>) };
    let next = state.handler.on_event(LoopEvent::TimerFired);
    state.reschedule_timer(next);
}

extern "C" fn on_system_power<H: EventHandler>(
    ctx: *mut c_void,
    _service: IoService,
    message_type: NaturalT,
    message_argument: *mut c_void,
) {
    let state = unsafe { &mut *(ctx as *mut LoopState<H>) };
    match message_type {
        K_IO_MESSAGE_CAN_SYSTEM_SLEEP => unsafe {
            IOAllowPowerChange(state.root_power_port, message_argument as isize);
        },
        K_IO_MESSAGE_SYSTEM_WILL_SLEEP => {
            let next = state.handler.on_event(LoopEvent::WillSleep);
            state.reschedule_timer(next);
            unsafe {
                IOAllowPowerChange(state.root_power_port, message_argument as isize);
            }
        }
        K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON => {
            let next = state.handler.on_event(LoopEvent::DidWake);
            state.reschedule_timer(next);
        }
        _ => {}
    }
}

extern "C" fn on_ipc_socket<H: EventHandler>(
    _s: CFSocketRef,
    _cb_type: CFOptionFlags,
    _addr: *const c_void,
    _data: *const c_void,
    ctx: *mut c_void,
) {
    let state = unsafe { &mut *(ctx as *mut LoopState<H>) };
    let next = state.handler.on_event(LoopEvent::SocketReadable);
    state.reschedule_timer(next);
}

extern "C" fn on_signal_pipe<H: EventHandler>(
    _s: CFSocketRef,
    _cb_type: CFOptionFlags,
    _addr: *const c_void,
    _data: *const c_void,
    ctx: *mut c_void,
) {
    let state = unsafe { &mut *(ctx as *mut LoopState<H>) };
    let mut buf = [0u8; 16];
    unsafe {
        let _ = read(state.sig_read_fd, buf.as_mut_ptr() as *mut c_void, buf.len());
        CFRunLoopStop(state.run_loop);
    }
}

fn set_nonblocking(fd: RawFd) {
    unsafe {
        let flags = fcntl(fd, F_GETFL);
        if flags >= 0 {
            let _ = fcntl(fd, F_SETFL, flags | O_NONBLOCK);
        }
    }
}

pub fn run_event_loop<H: EventHandler>(
    ipc_listener_fd: RawFd,
    initial_timer_secs: Option<u64>,
    handler: &mut H,
) -> Result<(), String> {
    let mut sig_fds: [c_int; 2] = [-1, -1];
    if unsafe { pipe(sig_fds.as_mut_ptr()) } != 0 {
        return Err("Failed to create signal self-pipe".into());
    }
    set_nonblocking(sig_fds[0]);
    set_nonblocking(sig_fds[1]);
    SIGNAL_PIPE_WRITE_FD.store(sig_fds[1], Ordering::SeqCst);
    unsafe {
        signal(SIGINT, handle_posix_signal);
        signal(SIGTERM, handle_posix_signal);
    }

    let run_loop = unsafe { CFRunLoopGetCurrent() };
    let mut state = Box::new(LoopState {
        handler,
        run_loop,
        timer: std::ptr::null_mut(),
        root_power_port: 0,
        sig_read_fd: sig_fds[0],
    });
    let state_ptr = state.as_mut() as *mut LoopState<H> as *mut c_void;

    // 1. Adaptive CFRunLoopTimer (single reusable timer, paused far in future when idle on battery).
    let mut timer_ctx = CFRunLoopTimerContext {
        version: 0,
        info: state_ptr,
        retain: std::ptr::null(),
        release: std::ptr::null(),
        copy_description: std::ptr::null(),
    };
    let first_fire = unsafe {
        match initial_timer_secs {
            Some(s) => CFAbsoluteTimeGetCurrent() + (s.max(1) as CFTimeInterval),
            None => CFAbsoluteTimeGetCurrent() + FAR_FUTURE_SECS,
        }
    };
    let timer = unsafe {
        CFRunLoopTimerCreate(
            kCFAllocatorDefault,
            first_fire,
            FAR_FUTURE_SECS,
            0,
            0,
            on_timer::<H>,
            &mut timer_ctx,
        )
    };
    state.timer = timer;
    if !timer.is_null() {
        unsafe {
            CFRunLoopAddTimer(run_loop, timer, kCFRunLoopCommonModes);
        }
    }

    // 2. Power source change notification source (fires on battery %, AC plug/unplug, charging changes).
    let ps_source = unsafe { IOPSNotificationCreateRunLoopSource(on_power_source::<H>, state_ptr) };
    if !ps_source.is_null() {
        unsafe {
            CFRunLoopAddSource(run_loop, ps_source, kCFRunLoopCommonModes);
        }
    }

    // 3. System sleep/wake notification source.
    let mut notify_port: IoNotificationPortRef = std::ptr::null_mut();
    let mut notifier: IoObject = 0;
    let root_power_port = unsafe {
        IORegisterForSystemPower(
            state_ptr,
            &mut notify_port,
            on_system_power::<H>,
            &mut notifier,
        )
    };
    state.root_power_port = root_power_port;
    let pwr_source = if root_power_port != 0 && !notify_port.is_null() {
        let src = unsafe { IONotificationPortGetRunLoopSource(notify_port) };
        if !src.is_null() {
            unsafe {
                CFRunLoopAddSource(run_loop, src, kCFRunLoopCommonModes);
            }
        }
        src
    } else {
        std::ptr::null_mut()
    };

    // 4. Unix IPC listener socket on the same CFRunLoop (zero extra threads).
    let ipc_ctx = CFSocketContext {
        version: 0,
        info: state_ptr,
        retain: std::ptr::null(),
        release: std::ptr::null(),
        copy_description: std::ptr::null(),
    };
    let ipc_cf_sock = unsafe {
        CFSocketCreateWithNative(
            kCFAllocatorDefault,
            ipc_listener_fd,
            K_CF_SOCKET_READ_CALLBACK,
            on_ipc_socket::<H>,
            &ipc_ctx,
        )
    };
    let ipc_source = if !ipc_cf_sock.is_null() {
        unsafe {
            CFSocketSetSocketFlags(ipc_cf_sock, K_CF_SOCKET_AUTO_REENABLE_READ);
            let src = CFSocketCreateRunLoopSource(kCFAllocatorDefault, ipc_cf_sock, 0);
            if !src.is_null() {
                CFRunLoopAddSource(run_loop, src, kCFRunLoopCommonModes);
            }
            src
        }
    } else {
        std::ptr::null_mut()
    };

    // 5. Signal pipe socket on the same CFRunLoop.
    let sig_ctx = CFSocketContext {
        version: 0,
        info: state_ptr,
        retain: std::ptr::null(),
        release: std::ptr::null(),
        copy_description: std::ptr::null(),
    };
    let sig_cf_sock = unsafe {
        CFSocketCreateWithNative(
            kCFAllocatorDefault,
            sig_fds[0],
            K_CF_SOCKET_READ_CALLBACK,
            on_signal_pipe::<H>,
            &sig_ctx,
        )
    };
    let sig_source = if !sig_cf_sock.is_null() {
        unsafe {
            CFSocketSetSocketFlags(sig_cf_sock, K_CF_SOCKET_AUTO_REENABLE_READ);
            let src = CFSocketCreateRunLoopSource(kCFAllocatorDefault, sig_cf_sock, 0);
            if !src.is_null() {
                CFRunLoopAddSource(run_loop, src, kCFRunLoopCommonModes);
            }
            src
        }
    } else {
        std::ptr::null_mut()
    };

    // Block in kernel run loop until SIGINT/SIGTERM arrives.
    unsafe {
        CFRunLoopRun();
    }

    // Clean teardown in reverse order.
    unsafe {
        if !sig_source.is_null() {
            CFRunLoopRemoveSource(run_loop, sig_source, kCFRunLoopCommonModes);
            CFRelease(sig_source as CFTypeRef);
        }
        if !sig_cf_sock.is_null() {
            CFSocketInvalidate(sig_cf_sock);
            CFRelease(sig_cf_sock as CFTypeRef);
        }
        if !ipc_source.is_null() {
            CFRunLoopRemoveSource(run_loop, ipc_source, kCFRunLoopCommonModes);
            CFRelease(ipc_source as CFTypeRef);
        }
        if !ipc_cf_sock.is_null() {
            CFSocketInvalidate(ipc_cf_sock);
            CFRelease(ipc_cf_sock as CFTypeRef);
        }
        if !pwr_source.is_null() {
            CFRunLoopRemoveSource(run_loop, pwr_source, kCFRunLoopCommonModes);
        }
        if root_power_port != 0 {
            IODeregisterForSystemPower(&mut notifier);
            if !notify_port.is_null() {
                IONotificationPortDestroy(notify_port);
            }
            IOServiceClose(root_power_port);
        }
        if !ps_source.is_null() {
            CFRunLoopRemoveSource(run_loop, ps_source, kCFRunLoopCommonModes);
            CFRelease(ps_source as CFTypeRef);
        }
        if !timer.is_null() {
            CFRunLoopRemoveTimer(run_loop, timer, kCFRunLoopCommonModes);
            CFRunLoopTimerInvalidate(timer);
            CFRelease(timer as CFTypeRef);
        }
        SIGNAL_PIPE_WRITE_FD.store(-1, Ordering::SeqCst);
        close(sig_fds[0]);
        close(sig_fds[1]);
    }

    Ok(())
}
