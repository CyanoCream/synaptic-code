//! Yang khusus milik HP: izin berkas, papan klip, layar tetap menyala, dan hal yang memang tidak ada di HP.
use synaptic_core::application::ports::{Bots, BrowserTab, Browsers};

pub struct NoBrowsers;

impl Browsers for NoBrowsers {
    fn available(&self) -> bool {
        false
    }
    fn launch(&self, _: &str, _: bool) -> Result<Box<dyn BrowserTab>, String> {
        Err("The browser is only available to agents on a computer.".into())
    }
}

pub struct NoBots;

impl Bots for NoBots {
    fn verify(&self, _: &str) -> Result<String, String> {
        Err("Bot Telegram diatur di aplikasi komputer.".into())
    }
}

#[cfg(target_os = "android")]
pub use android::{Awake, Phone};
#[cfg(not(target_os = "android"))]
pub use desk::Desk;

#[cfg(target_os = "android")]
mod android {
    use crate::application::Device;
    use android_activity::{AndroidApp, WindowManagerFlags};
    use jni::errors::Error;
    use jni::objects::{Global, JObject, JString, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use synaptic_core::application::ports::Power;

    pub struct Phone {
        app: AndroidApp,
        /// Izin ditanyakan ke Android paling sering sekali per detik.
        allowed: Mutex<Option<(Instant, bool)>>,
    }

    impl Phone {
        pub fn new(app: AndroidApp) -> Self {
            Self { app, allowed: Mutex::new(None) }
        }

        fn java<T>(&self, f: impl FnOnce(&mut Env, &JObject) -> Result<T, Error>) -> Result<T, Error> {
            // Penunjuk JVM ini berasal dari Android dan berlaku selama proses hidup.
            let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast()) };
            let raw = self.app.activity_as_ptr() as jni::sys::jobject;
            vm.attach_current_thread(|env| {
                // Activity adalah acuan global milik AndroidApp: dipinjam saja, tidak dihapus di sini.
                let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
                let activity: &JObject = &activity;
                f(env, activity)
            })
        }

        fn settings_page(&self, action: &str, own: bool) -> Result<(), Error> {
            self.java(|env, activity| {
                let action = JString::new(env, action)?;
                let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&action)])?;
                if own {
                    let to = JString::new(env, "package:id.synapticai.code")?;
                    let uri = env.call_static_method(jni_str!("android/net/Uri"), jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&to)])?.l()?;
                    env.call_method(&intent, jni_str!("setData"), jni_sig!("(Landroid/net/Uri;)Landroid/content/Intent;"), &[JValue::Object(&uri)])?;
                }
                env.call_method(activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
                Ok(())
            })
        }
    }

    impl Device for Phone {
        fn files_allowed(&self) -> bool {
            let mut last = self.allowed.lock().unwrap();
            if let Some((_, ok)) = last.filter(|(t, _)| t.elapsed() < Duration::from_secs(1)) {
                return ok;
            }
            let ok = self.java(|env, _| env.call_static_method(jni_str!("android/os/Environment"), jni_str!("isExternalStorageManager"), jni_sig!("()Z"), &[])?.z()).unwrap_or(false);
            *last = Some((Instant::now(), ok));
            ok
        }

        fn ask_files(&self) -> Result<(), String> {
            self.settings_page("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION", true)
                // Sebagian HP hanya punya halaman daftar semua aplikasi.
                .or_else(|_| self.settings_page("android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION", false))
                .map_err(|e| format!("Halaman izin tidak bisa dibuka: {e}"))
        }

        fn clipboard(&self) -> Option<String> {
            self.java(|env, activity| {
                let name = JString::new(env, "clipboard")?;
                let board = env.call_method(activity, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?.l()?;
                let clip = env.call_method(&board, jni_str!("getPrimaryClip"), jni_sig!("()Landroid/content/ClipData;"), &[])?.l()?;
                if clip.is_null() || env.call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?.i()? == 0 {
                    return Ok(None);
                }
                let item = env.call_method(&clip, jni_str!("getItemAt"), jni_sig!("(I)Landroid/content/ClipData$Item;"), &[JValue::Int(0)])?.l()?;
                let text = env.call_method(&item, jni_str!("coerceToText"), jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"), &[JValue::Object(activity)])?.l()?;
                if text.is_null() {
                    return Ok(None);
                }
                let text = env.call_method(&text, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                env.cast_local::<JString>(text)?.try_to_string(env).map(Some)
            })
            .ok()
            .flatten()
        }
    }

    /// Android bisa membekukan aplikasi yang layarnya mati, jadi layar dijaga menyala selama agent bekerja.
    pub struct Awake {
        app: AndroidApp,
        on: Mutex<bool>,
    }

    impl Awake {
        pub fn new(app: AndroidApp) -> Self {
            Self { app, on: Mutex::new(false) }
        }
    }

    impl Power for Awake {
        fn keep_awake(&self, on: bool) {
            let mut now = self.on.lock().unwrap();
            if *now != on {
                *now = on;
                let (flag, none) = (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
                if on { self.app.set_window_flags(flag, none) } else { self.app.set_window_flags(none, flag) }
            }
        }
        fn lid_stays_on(&self) -> Option<bool> {
            None
        }
        fn set_lid(&self, _: bool) -> Result<(), String> {
            Err("Pengaturan ini hanya ada di laptop.".into())
        }
    }
}

/// Pengganti saat tampilan HP dicoba di komputer.
#[cfg(not(target_os = "android"))]
mod desk {
    use crate::application::Device;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use synaptic_core::application::ports::Power;

    #[derive(Default)]
    pub struct Desk(AtomicBool);

    impl Device for Desk {
        fn files_allowed(&self) -> bool {
            self.0.load(Relaxed)
        }
        fn ask_files(&self) -> Result<(), String> {
            self.0.store(true, Relaxed);
            Ok(())
        }
        fn clipboard(&self) -> Option<String> {
            None
        }
    }

    impl Power for Desk {
        fn keep_awake(&self, _: bool) {}
        fn lid_stays_on(&self) -> Option<bool> {
            None
        }
        fn set_lid(&self, _: bool) -> Result<(), String> {
            Ok(())
        }
    }
}
