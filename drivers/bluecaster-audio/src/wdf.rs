//! Small wrappers over the WDF calls the driver makes: object contexts,
//! attribute initialisers and the spin lock.

use core::mem::size_of;

use wdk_sys::{
    _WDF_EXECUTION_LEVEL, _WDF_SYNCHRONIZATION_SCOPE, NTSTATUS, ULONG, WDF_OBJECT_ATTRIBUTES,
    WDF_OBJECT_CONTEXT_TYPE_INFO, WDFOBJECT, WDFSPINLOCK, call_unsafe_wdf_function_binding,
};

/// ASCII text as the UTF-16 Windows wants
pub const fn utf16<const N: usize>(ascii: &[u8; N]) -> [u16; N] {
    let mut text = [0; N];
    let mut i = 0;
    while i < N {
        text[i] = ascii[i] as u16;
        i += 1;
    }
    text
}

/// Ok for a success status, the status itself otherwise
pub fn check(status: NTSTATUS) -> Result<(), NTSTATUS> {
    if status >= 0 { Ok(()) } else { Err(status) }
}

/// The status a callback returns for a result
pub fn status(result: Result<(), NTSTATUS>) -> NTSTATUS {
    result.err().unwrap_or(wdk_sys::STATUS_SUCCESS)
}

/// A WDF_OBJECT_CONTEXT_TYPE_INFO in a static (it points at itself)
#[repr(transparent)]
pub struct ContextTypeInfo(pub WDF_OBJECT_CONTEXT_TYPE_INFO);

// SAFETY: written once at compile time, only read afterwards; the raw
// pointers inside point at 'static data.
unsafe impl Sync for ContextTypeInfo {}

/// Declares a context type: `context!(DeviceContext, DEVICE_CONTEXT_INFO,
/// device_context)` makes the static type info and
/// `unsafe fn device_context(WDFOBJECT) -> *mut DeviceContext`.
/// WDF zero-fills every new context.
macro_rules! context {
    ($ty:ty, $info:ident, $getter:ident) => {
        static $info: $crate::wdf::ContextTypeInfo =
            $crate::wdf::ContextTypeInfo(wdk_sys::WDF_OBJECT_CONTEXT_TYPE_INFO {
                Size: core::mem::size_of::<wdk_sys::WDF_OBJECT_CONTEXT_TYPE_INFO>() as wdk_sys::ULONG,
                ContextName: concat!(stringify!($ty), "\0").as_ptr().cast(),
                ContextSize: core::mem::size_of::<$ty>(),
                // Its own address, as WDF_DECLARE_CONTEXT_TYPE sets it
                UniqueType: &raw const $info.0,
                EvtDriverGetUniqueContextType: None,
            });

        /// The context of `handle`.
        ///
        /// # Safety
        /// `handle` is a live WDF object created with this context type.
        unsafe fn $getter(handle: wdk_sys::WDFOBJECT) -> *mut $ty {
            // SAFETY: the caller guarantees the handle and its context type.
            unsafe {
                wdk_sys::call_unsafe_wdf_function_binding!(WdfObjectGetTypedContextWorker, handle, $info.0.UniqueType)
            }
            .cast::<$ty>()
        }
    };
}
pub(crate) use context;

/// WDF_OBJECT_ATTRIBUTES_INIT
pub fn attributes() -> WDF_OBJECT_ATTRIBUTES {
    WDF_OBJECT_ATTRIBUTES {
        Size: size_of::<WDF_OBJECT_ATTRIBUTES>() as ULONG,
        ExecutionLevel: _WDF_EXECUTION_LEVEL::WdfExecutionLevelInheritFromParent,
        SynchronizationScope: _WDF_SYNCHRONIZATION_SCOPE::WdfSynchronizationScopeInheritFromParent,
        ..Default::default()
    }
}

/// WDF_OBJECT_ATTRIBUTES_INIT_CONTEXT_TYPE
pub fn attributes_with(info: &'static ContextTypeInfo) -> WDF_OBJECT_ATTRIBUTES {
    WDF_OBJECT_ATTRIBUTES { ContextTypeInfo: &raw const info.0, ..attributes() }
}

/// Attributes of an object WDF deletes with `parent`
pub fn attributes_parent(parent: WDFOBJECT) -> WDF_OBJECT_ATTRIBUTES {
    WDF_OBJECT_ATTRIBUTES { ParentObject: parent, ..attributes() }
}

/// Runs `f` while holding `lock` (IRQL is DISPATCH_LEVEL inside).
///
/// # Safety
/// `lock` is a live spin lock the caller does not hold, at IRQL <= DISPATCH_LEVEL.
pub unsafe fn locked<R>(lock: WDFSPINLOCK, f: impl FnOnce() -> R) -> R {
    // SAFETY: guaranteed by the caller.
    unsafe { call_unsafe_wdf_function_binding!(WdfSpinLockAcquire, lock) };
    let result = f();
    // SAFETY: acquired above.
    unsafe { call_unsafe_wdf_function_binding!(WdfSpinLockRelease, lock) };
    result
}
