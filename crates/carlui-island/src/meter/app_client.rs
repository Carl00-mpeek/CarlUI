//! Bu modül "yalnızca şarkıyı çalan uygulamayı nasıl dinleriz?" sorununu
//! çözüyor: Windows 10 2004'ten beri sanal bir aygıt, tek bir sürecin (ve alt
//! süreçlerinin) sesini ayrı verir. Aygıt eşzamansız açılır; burada sonucu
//! beklenir. Daha eski Windows'ta hata döner, çağıran karışık sese geçer.

use std::sync::mpsc::{channel, Sender};
use windows::{
    core::*,
    Win32::{Foundation::E_FAIL, Media::Audio::*, System::Variant::VT_BLOB},
};

/// `PROPVARIANT`'ın `VT_BLOB` hâli; windows-core bunu kuracak bir yol sunmuyor.
#[repr(C)]
struct BlobVariant {
    vt: u16,
    reserved: [u16; 3],
    size: u32,
    data: *const AUDIOCLIENT_ACTIVATION_PARAMS,
}
const _: () = assert!(size_of::<BlobVariant>() == size_of::<PROPVARIANT>());

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Option<&IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// `pid` ve alt süreçlerinin sesini yakalayacak, henüz başlatılmamış istemci.
pub fn open(pid: u32) -> Result<IAudioClient> {
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let var = BlobVariant { vt: VT_BLOB.0, reserved: [0; 3], size: size_of_val(&params) as u32, data: &params };
    let (tx, rx) = channel();
    let done: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
    unsafe {
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&var as *const _ as *const PROPVARIANT), &done)?;
        // Süre sınırı yok: `params` iş bitmeden ölmemeli. Windows her durumda haber verir.
        let _ = rx.recv();
        let (mut hr, mut out) = (HRESULT(0), None);
        op.GetActivateResult(&mut hr, &mut out)?;
        hr.ok()?;
        out.ok_or_else(|| Error::from(E_FAIL))?.cast()
    }
}
