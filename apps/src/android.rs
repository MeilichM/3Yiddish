use anyhow::{Context, Result};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JString, JValue},
};
use std::{cell::RefCell, os::fd::FromRawFd, sync::Mutex};
thread_local! {pub static APP:RefCell<Option<slint::android::AndroidApp>>=const{RefCell::new(None)};}
#[derive(Clone, Copy, PartialEq)]
pub enum Lifecycle {
    Resume,
    Pause,
    Stop,
}
thread_local! {
    pub static ON_LIFECYCLE: RefCell<Option<Box<dyn Fn(Lifecycle)>>> = const { RefCell::new(None) };
}
pub static EVENTS: Mutex<Vec<(i32, String)>> = Mutex::new(Vec::new());
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_tripleu_yiddish_MainActivity_result(
    mut env: JNIEnv,
    _obj: JObject,
    request: i32,
    data: JString,
) {
    let value = if data.is_null() {
        String::new()
    } else {
        match env.get_string(&data) {
            Ok(s) => s.into(),
            Err(_) => return,
        }
    };
    if let Ok(mut q) = EVENTS.lock() {
        q.push((request, value))
    }
}
fn with_activity<T>(f: impl FnOnce(JavaVM, &JObject) -> Result<T>) -> Result<T> {
    APP.with_borrow(|app| {
        let app = app.as_ref().context("Activity unavailable")?;
        // The activity owns these JNI references for the duration of android_main.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        f(vm, &activity)
    })
}

pub fn call(op: i32, arg: &str) -> Result<String> {
    with_activity(|vm, activity| {
        let mut env = vm.attach_current_thread()?;
        bridge(&mut env, activity, op, arg)
    })
}

// Keep only an owned JNI reference across threads. A cloud-backed provider
// can block even while querying the name or opening its file descriptor.
pub struct DocumentProvider {
    vm: JavaVM,
    activity: GlobalRef,
}

impl DocumentProvider {
    pub fn new() -> Result<Self> {
        with_activity(|vm, activity| {
            let activity = vm.attach_current_thread()?.new_global_ref(activity)?;
            Ok(Self { vm, activity })
        })
    }

    pub fn names(self, uris: Vec<String>) -> Result<Vec<(String, String)>> {
        let mut env = self.vm.attach_current_thread()?;
        let activity = &self.activity;
        uris.into_iter()
            .map(|uri| {
                let name = bridge(&mut env, activity.as_obj(), 9, &uri)
                    .context("Cannot read the selected filename")?;
                Ok((name, uri))
            })
            .collect()
    }

    pub fn document(&self, uri: &str, write: bool) -> Result<std::fs::File> {
        let mut env = self.vm.attach_current_thread()?;
        let fd = bridge(
            &mut env,
            self.activity.as_obj(),
            if write { 8 } else { 7 },
            uri,
        )
        .context("Cannot open the selected document")?;
        take_file(fd)
    }

    pub fn open(&self, uri: &str) -> Result<(String, std::fs::File)> {
        let mut env = self.vm.attach_current_thread()?;
        let activity = &self.activity;
        let name = bridge(&mut env, activity.as_obj(), 9, uri)
            .context("Cannot read the selected filename")?;
        let fd =
            bridge(&mut env, activity.as_obj(), 7, uri).context("Cannot open the selected file")?;
        Ok((name, take_file(fd)?))
    }
}

fn bridge(env: &mut JNIEnv, activity: &JObject, op: i32, arg: &str) -> Result<String> {
    let res = env.with_local_frame(16, |e| -> jni::errors::Result<String> {
        let input = e.new_string(arg)?;
        let out = JString::from(
            e.call_method(
                activity,
                "bridge",
                "(ILjava/lang/String;)Ljava/lang/String;",
                &[JValue::Int(op), JValue::Object(&input)],
            )?
            .l()?,
        );
        Ok(e.get_string(&out)?.into())
    });
    if res.is_err() {
        env.exception_clear()?;
    }
    res.context("Android could not complete this action")
}

fn take_file(fd: String) -> Result<std::fs::File> {
    let fd: i32 = fd.parse()?;
    anyhow::ensure!(fd >= 0, "Document unavailable");
    // ParcelFileDescriptor.detachFd transfers ownership to this File.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}
