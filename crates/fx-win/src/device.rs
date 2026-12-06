//! Volumes montés ou retirés (clé USB, disque externe et chacune de ses partitions) :
//! Windows diffuse `WM_DEVICECHANGE` à toutes les fenêtres de premier niveau, un message
//! par volume. Pas de thread ni d'enregistrement : le message arrive dans la boucle de la
//! fenêtre.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::WM_DEVICECHANGE;

const SUBCLASS_ID: usize = 0x666F_6C66;
/// `DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE` (dbt.h).
const DBT_DEVICEARRIVAL: usize = 0x8000;
const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
/// `DBT_DEVTYP_VOLUME` : en-tête `DEV_BROADCAST_HDR` d'un volume logique.
const DBT_DEVTYP_VOLUME: u32 = 2;

type Sink = Box<dyn Fn()>;

/// Appelle `sink` (sur le thread de la fenêtre `hwnd`, dans sa boucle de messages) à chaque
/// volume monté ou retiré. Une seule fois par fenêtre.
pub fn on_volume_change(hwnd: isize, sink: impl Fn() + 'static) -> bool {
    let boxed: Box<Sink> = Box::new(Box::new(sink));
    let data = Box::into_raw(boxed) as usize;
    // SAFETY: fenêtre du thread courant ; `data` (jamais libéré : vit autant que la fenêtre,
    // c'est-à-dire autant que le processus) est relu par `proc`.
    unsafe { SetWindowSubclass(HWND(hwnd as *mut _), Some(proc), SUBCLASS_ID, data) }.as_bool()
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_DEVICECHANGE
        && matches!(wparam.0, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE)
        && lparam.0 != 0
    {
        // SAFETY: pour ces deux événements, LPARAM désigne un `DEV_BROADCAST_HDR` valide
        // pendant l'appel (dbch_size, dbch_devicetype, dbch_reserved : trois DWORD).
        let devicetype = unsafe { *(lparam.0 as *const u32).add(1) };
        if devicetype == DBT_DEVTYP_VOLUME {
            // SAFETY: `data` est le `Sink` installé par `on_volume_change`, jamais libéré.
            let sink = unsafe { &*(data as *const Sink) };
            sink();
        }
    }
    // SAFETY: transmission au traitement par défaut de la chaîne de sous-classes.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
