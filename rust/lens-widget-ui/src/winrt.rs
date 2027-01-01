//! WinRT workers have their own MTA. Completed delegates only signal the
//! requesting thread, so GetResults (including non-Agile objects) stays there.
use std::{marker::PhantomData, rc::Rc, sync::mpsc, time::Duration};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_core::{Error, HRESULT, Result, RuntimeType};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

mod media;
mod notifications;

struct Apartment(PhantomData<Rc<()>>);
impl Apartment {
    fn enter() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self(PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, ms: u64) -> Result<T> {
    let (signal, ready) = mpsc::sync_channel(1);
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = signal.try_send(());
        Ok(())
    }))?;
    if ready.recv_timeout(Duration::from_millis(ms)).is_err() {
        let _ = op.Cancel();
        return Err(Error::from_hresult(HRESULT::from_win32(1460)));
    }
    op.GetResults()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn already_finished_operations_are_signalled_synchronously() {
        assert_eq!(wait(IAsyncOperation::<u32>::ready(Ok(31)), 0).unwrap(), 31);
        let code = HRESULT::from_win32(5);
        let failure = IAsyncOperation::<u32>::ready(Err(Error::from_hresult(code)));
        assert_eq!(wait(failure, 0).unwrap_err().code(), code);
    }
}
