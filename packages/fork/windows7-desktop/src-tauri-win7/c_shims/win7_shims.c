/*
 * Windows 7 SP1 x64 (NT 6.1) Native Import Compatibility Shims.
 *
 * Compiled with `_WIN32_WINNT = 0x0601` and static CRT (`/MT`) so this translation unit
 * only calls genuine Windows 7 SP1 kernel32 / advapi32 / ole32 primitives, while exporting
 * `__imp_*` pointers that satisfy Rust 1.94 `std`, `tokio`, `parking_lot`, `tracing`,
 * `windows-core` 0.62 (`combase.dll` raw-dylib bindings), and unused Win10 Passkey/WinRT
 * plugin imports without emitting any Win8/Win10 PE imports.
 */
#define _WIN32_WINNT 0x0601
#define WINVER 0x0601
#define WIN32_LEAN_AND_MEAN
#define CERT_CHAIN_PARA_HAS_EXTRA_FIELDS
#define _OLE32_
#include <windows.h>
#include <wincrypt.h>
#include <stddef.h>
#include <stdint.h>

#ifndef COINIT_MULTITHREADED
#define COINIT_MULTITHREADED 0x0
#endif

#ifndef CLSCTX_INPROC_SERVER
#define CLSCTX_INPROC_SERVER 0x1
#endif

/* Win7 native RtlGenRandom exported by advapi32.dll as SystemFunction036 */
BOOLEAN WINAPI SystemFunction036(PVOID RandomBuffer, ULONG RandomBufferLength);

/* --- 1. ProcessPrng (replaces bcryptprimitives.dll!ProcessPrng) --- */
BOOL WINAPI win7_shim_ProcessPrng(PBYTE pbData, SIZE_T cbData) {
    PBYTE cursor = pbData;
    SIZE_T remaining = cbData;
    while (remaining > 0) {
        ULONG chunk = (remaining > 0x7FFFFFFFUL) ? 0x7FFFFFFFUL : (ULONG)remaining;
        if (!SystemFunction036(cursor, chunk)) {
            return FALSE;
        }
        cursor += chunk;
        remaining -= chunk;
    }
    return TRUE;
}

/* --- 2. GetSystemTimePreciseAsFileTime (replaces Win8 kernel32 import) --- */
typedef VOID (WINAPI *PFN_GetSystemTimePreciseAsFileTime)(LPFILETIME);
static INIT_ONCE g_time_init = INIT_ONCE_STATIC_INIT;
static PFN_GetSystemTimePreciseAsFileTime g_pfn_precise_time = NULL;

static BOOL CALLBACK init_precise_time_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    if (k32) {
        g_pfn_precise_time = (PFN_GetSystemTimePreciseAsFileTime)GetProcAddress(
            k32, "GetSystemTimePreciseAsFileTime"
        );
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

VOID WINAPI win7_shim_GetSystemTimePreciseAsFileTime(LPFILETIME lpSystemTimeAsFileTime) {
    InitOnceExecuteOnce(&g_time_init, init_precise_time_cb, NULL, NULL);
    if (g_pfn_precise_time) {
        g_pfn_precise_time(lpSystemTimeAsFileTime);
    } else {
        GetSystemTimeAsFileTime(lpSystemTimeAsFileTime);
    }
}

/* --- 3. WaitOnAddress / WakeByAddressSingle / WakeByAddressAll (Win7 SRWLOCK + CV) --- */
typedef BOOL (WINAPI *PFN_WaitOnAddress)(volatile VOID*, PVOID, SIZE_T, DWORD);
typedef VOID (WINAPI *PFN_WakeByAddress)(PVOID);

typedef struct {
    SRWLOCK lock;
    CONDITION_VARIABLE cv;
} Win7WaitBucket;

#define WIN7_WAIT_BUCKET_COUNT 64
static INIT_ONCE g_wait_init = INIT_ONCE_STATIC_INIT;
static Win7WaitBucket g_buckets[WIN7_WAIT_BUCKET_COUNT];
static PFN_WaitOnAddress g_pfn_wait_on_addr = NULL;
static PFN_WakeByAddress g_pfn_wake_single = NULL;
static PFN_WakeByAddress g_pfn_wake_all = NULL;

static BOOL CALLBACK init_wait_on_addr_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    int i;
    HMODULE mod;
    for (i = 0; i < WIN7_WAIT_BUCKET_COUNT; ++i) {
        InitializeSRWLock(&g_buckets[i].lock);
        InitializeConditionVariable(&g_buckets[i].cv);
    }
    mod = LoadLibraryW(L"api-ms-win-core-synch-l1-2-0.dll");
    if (mod) {
        g_pfn_wait_on_addr = (PFN_WaitOnAddress)GetProcAddress(mod, "WaitOnAddress");
        g_pfn_wake_single = (PFN_WakeByAddress)GetProcAddress(mod, "WakeByAddressSingle");
        g_pfn_wake_all = (PFN_WakeByAddress)GetProcAddress(mod, "WakeByAddressAll");
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

static Win7WaitBucket* bucket_for_address(const volatile void *addr) {
    uintptr_t v = (uintptr_t)addr;
    size_t idx = (size_t)(((v >> 3) ^ (v >> 9)) & (WIN7_WAIT_BUCKET_COUNT - 1));
    return &g_buckets[idx];
}

static int memory_matches_atomic(const volatile void *addr, const void *cmp, SIZE_T sz) {
    switch (sz) {
        case 1:
            return *(const volatile uint8_t *)addr == *(const uint8_t *)cmp;
        case 2:
            return *(const volatile uint16_t *)addr == *(const uint16_t *)cmp;
        case 4:
            return *(const volatile uint32_t *)addr == *(const uint32_t *)cmp;
        case 8:
            return *(const volatile uint64_t *)addr == *(const uint64_t *)cmp;
        default:
            return -1;
    }
}

BOOL WINAPI win7_shim_WaitOnAddress(
    volatile VOID *Address,
    PVOID CompareAddress,
    SIZE_T AddressSize,
    DWORD dwMilliseconds
) {
    Win7WaitBucket *b;
    ULONGLONG start_tick;

    InitOnceExecuteOnce(&g_wait_init, init_wait_on_addr_cb, NULL, NULL);
    if (g_pfn_wait_on_addr && g_pfn_wake_single && g_pfn_wake_all) {
        return g_pfn_wait_on_addr(Address, CompareAddress, AddressSize, dwMilliseconds);
    }

    if (!Address || !CompareAddress ||
        (AddressSize != 1 && AddressSize != 2 && AddressSize != 4 && AddressSize != 8)) {
        SetLastError(ERROR_INVALID_PARAMETER);
        return FALSE;
    }

    b = bucket_for_address(Address);
    start_tick = GetTickCount64();

    AcquireSRWLockExclusive(&b->lock);
    while (memory_matches_atomic(Address, CompareAddress, AddressSize) == 1) {
        DWORD wait_ms = INFINITE;
        if (dwMilliseconds != INFINITE) {
            ULONGLONG elapsed = GetTickCount64() - start_tick;
            if (elapsed >= (ULONGLONG)dwMilliseconds) {
                ReleaseSRWLockExclusive(&b->lock);
                SetLastError(ERROR_TIMEOUT);
                return FALSE;
            }
            wait_ms = dwMilliseconds - (DWORD)elapsed;
        }
        if (!SleepConditionVariableSRW(&b->cv, &b->lock, wait_ms, 0)) {
            DWORD err = GetLastError();
            ReleaseSRWLockExclusive(&b->lock);
            SetLastError(err);
            return FALSE;
        }
    }
    ReleaseSRWLockExclusive(&b->lock);
    return TRUE;
}

VOID WINAPI win7_shim_WakeByAddressSingle(PVOID Address) {
    Win7WaitBucket *b;
    InitOnceExecuteOnce(&g_wait_init, init_wait_on_addr_cb, NULL, NULL);
    if (g_pfn_wait_on_addr && g_pfn_wake_single && g_pfn_wake_all) {
        g_pfn_wake_single(Address);
        return;
    }
    b = bucket_for_address(Address);
    AcquireSRWLockExclusive(&b->lock);
    ReleaseSRWLockExclusive(&b->lock);
    WakeAllConditionVariable(&b->cv);
}

VOID WINAPI win7_shim_WakeByAddressAll(PVOID Address) {
    Win7WaitBucket *b;
    InitOnceExecuteOnce(&g_wait_init, init_wait_on_addr_cb, NULL, NULL);
    if (g_pfn_wait_on_addr && g_pfn_wake_single && g_pfn_wake_all) {
        g_pfn_wake_all(Address);
        return;
    }
    b = bucket_for_address(Address);
    AcquireSRWLockExclusive(&b->lock);
    ReleaseSRWLockExclusive(&b->lock);
    WakeAllConditionVariable(&b->cv);
}

/* --- 4. OLE32 / COM Base Forwarding (replaces Win8 combase.dll raw-dylib imports) --- */
typedef HRESULT (WINAPI *PFN_CoInitializeEx)(LPVOID, DWORD);
typedef LPVOID  (WINAPI *PFN_CoTaskMemAlloc)(SIZE_T);
typedef VOID    (WINAPI *PFN_CoTaskMemFree)(LPVOID);
typedef HRESULT (WINAPI *PFN_CoCreateFreeThreadedMarshaler)(PVOID, PVOID*);
typedef HRESULT (WINAPI *PFN_CoCreateInstance)(const GUID*, PVOID, DWORD, const GUID*, PVOID*);
typedef HRESULT (WINAPI *PFN_CoIncrementMTAUsage)(PVOID*);
typedef HRESULT (WINAPI *PFN_RoGetAgileReference)(DWORD, const GUID*, PVOID, PVOID*);

static INIT_ONCE g_ole_init = INIT_ONCE_STATIC_INIT;
static PFN_CoInitializeEx g_pfn_CoInitializeEx = NULL;
static PFN_CoTaskMemAlloc g_pfn_CoTaskMemAlloc = NULL;
static PFN_CoTaskMemFree g_pfn_CoTaskMemFree = NULL;
static PFN_CoCreateFreeThreadedMarshaler g_pfn_CoCreateFTM = NULL;
static PFN_CoCreateInstance g_pfn_CoCreateInstance = NULL;
static PFN_CoIncrementMTAUsage g_pfn_CoIncrementMTA = NULL;
static PFN_RoGetAgileReference g_pfn_RoGetAgileRef = NULL;

static BOOL CALLBACK init_ole_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    HMODULE ole = GetModuleHandleW(L"ole32.dll");
    HMODULE combase;
    if (!ole) {
        ole = LoadLibraryW(L"ole32.dll");
    }
    if (ole) {
        g_pfn_CoInitializeEx = (PFN_CoInitializeEx)GetProcAddress(ole, "CoInitializeEx");
        g_pfn_CoTaskMemAlloc = (PFN_CoTaskMemAlloc)GetProcAddress(ole, "CoTaskMemAlloc");
        g_pfn_CoTaskMemFree = (PFN_CoTaskMemFree)GetProcAddress(ole, "CoTaskMemFree");
        g_pfn_CoCreateFTM = (PFN_CoCreateFreeThreadedMarshaler)GetProcAddress(
            ole, "CoCreateFreeThreadedMarshaler"
        );
        g_pfn_CoCreateInstance = (PFN_CoCreateInstance)GetProcAddress(ole, "CoCreateInstance");
        g_pfn_CoIncrementMTA = (PFN_CoIncrementMTAUsage)GetProcAddress(ole, "CoIncrementMTAUsage");
    }
    combase = GetModuleHandleW(L"combase.dll");
    if (combase) {
        if (!g_pfn_CoIncrementMTA) {
            g_pfn_CoIncrementMTA = (PFN_CoIncrementMTAUsage)GetProcAddress(
                combase, "CoIncrementMTAUsage"
            );
        }
        g_pfn_RoGetAgileRef = (PFN_RoGetAgileReference)GetProcAddress(
            combase, "RoGetAgileReference"
        );
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

LPVOID WINAPI win7_shim_CoTaskMemAlloc(SIZE_T cb) {
    InitOnceExecuteOnce(&g_ole_init, init_ole_cb, NULL, NULL);
    if (g_pfn_CoTaskMemAlloc) {
        return g_pfn_CoTaskMemAlloc(cb);
    }
    return HeapAlloc(GetProcessHeap(), 0, cb);
}

VOID WINAPI win7_shim_CoTaskMemFree(LPVOID pv) {
    if (!pv) {
        return;
    }
    InitOnceExecuteOnce(&g_ole_init, init_ole_cb, NULL, NULL);
    if (g_pfn_CoTaskMemFree) {
        g_pfn_CoTaskMemFree(pv);
    } else {
        HeapFree(GetProcessHeap(), 0, pv);
    }
}

HRESULT WINAPI win7_shim_CoCreateFreeThreadedMarshaler(PVOID punkOuter, PVOID *ppunkMarshal) {
    InitOnceExecuteOnce(&g_ole_init, init_ole_cb, NULL, NULL);
    if (g_pfn_CoCreateFTM) {
        return g_pfn_CoCreateFTM(punkOuter, ppunkMarshal);
    }
    if (ppunkMarshal) {
        *ppunkMarshal = NULL;
    }
    return E_NOTIMPL;
}

/* MTA keepalive fallback for CoIncrementMTAUsage on Win7 SP1 */
static INIT_ONCE g_mta_thread_init = INIT_ONCE_STATIC_INIT;

static DWORD WINAPI win7_mta_keepalive_thread(LPVOID param) {
    HRESULT hr = E_FAIL;
    HANDLE ready_ev = (HANDLE)param;
    if (g_pfn_CoInitializeEx) {
        hr = g_pfn_CoInitializeEx(NULL, COINIT_MULTITHREADED);
    }
    if (ready_ev) {
        SetEvent(ready_ev);
    }
    if (SUCCEEDED(hr)) {
        Sleep(INFINITE);
    }
    return 0;
}

static BOOL CALLBACK start_mta_keepalive_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE th = CreateThread(NULL, 0, win7_mta_keepalive_thread, ev, 0, NULL);
    if (th) {
        if (ev) {
            WaitForSingleObject(ev, 5000);
        }
        CloseHandle(th);
    }
    if (ev) {
        CloseHandle(ev);
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

HRESULT WINAPI win7_shim_CoIncrementMTAUsage(PVOID *pCookie) {
    if (!pCookie) {
        return E_INVALIDARG;
    }
    InitOnceExecuteOnce(&g_ole_init, init_ole_cb, NULL, NULL);
    if (g_pfn_CoIncrementMTA) {
        return g_pfn_CoIncrementMTA(pCookie);
    }
    InitOnceExecuteOnce(&g_mta_thread_init, start_mta_keepalive_cb, NULL, NULL);
    *pCookie = (PVOID)(uintptr_t)1;
    return S_OK;
}

/* Genuine Win7 IAgileReference implementation backed by ole32 StdGlobalInterfaceTable */
static const GUID WIN7_IID_IUnknown = {
    0x00000000, 0x0000, 0x0000, {0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}
};
static const GUID WIN7_IID_IAgileObject = {
    0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}
};
static const GUID WIN7_IID_IAgileReference = {
    0xc03f6a43, 0x65a4, 0x9818, {0x98, 0x7e, 0xe0, 0xb8, 0x10, 0xd2, 0xa6, 0xf2}
};
static const GUID WIN7_CLSID_StdGlobalInterfaceTable = {
    0x00000323, 0x0000, 0x0000, {0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}
};
static const GUID WIN7_IID_IGlobalInterfaceTable = {
    0x00000146, 0x0000, 0x0000, {0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}
};

static int guid_equals(const GUID *a, const GUID *b) {
    const uint64_t *pa = (const uint64_t *)a;
    const uint64_t *pb = (const uint64_t *)b;
    return pa[0] == pb[0] && pa[1] == pb[1];
}

typedef struct Win7IGlobalInterfaceTable Win7IGlobalInterfaceTable;
typedef struct {
    HRESULT (STDMETHODCALLTYPE *QueryInterface)(Win7IGlobalInterfaceTable *This, const GUID *riid, void **ppv);
    ULONG   (STDMETHODCALLTYPE *AddRef)(Win7IGlobalInterfaceTable *This);
    ULONG   (STDMETHODCALLTYPE *Release)(Win7IGlobalInterfaceTable *This);
    HRESULT (STDMETHODCALLTYPE *RegisterInterfaceInGlobal)(
        Win7IGlobalInterfaceTable *This, void *pUnk, const GUID *riid, DWORD *pdwCookie
    );
    HRESULT (STDMETHODCALLTYPE *RevokeInterfaceFromGlobal)(
        Win7IGlobalInterfaceTable *This, DWORD dwCookie
    );
    HRESULT (STDMETHODCALLTYPE *GetInterfaceFromGlobal)(
        Win7IGlobalInterfaceTable *This, DWORD dwCookie, const GUID *riid, void **ppv
    );
} Win7IGlobalInterfaceTableVtbl;

struct Win7IGlobalInterfaceTable {
    const Win7IGlobalInterfaceTableVtbl *lpVtbl;
};

typedef struct Win7AgileRef Win7AgileRef;
typedef struct {
    HRESULT (STDMETHODCALLTYPE *QueryInterface)(Win7AgileRef *This, const GUID *riid, void **ppv);
    ULONG   (STDMETHODCALLTYPE *AddRef)(Win7AgileRef *This);
    ULONG   (STDMETHODCALLTYPE *Release)(Win7AgileRef *This);
    HRESULT (STDMETHODCALLTYPE *Resolve)(Win7AgileRef *This, const GUID *riid, void **ppvObjectReference);
} Win7IAgileReferenceVtbl;

struct Win7AgileRef {
    const Win7IAgileReferenceVtbl *lpVtbl;
    volatile LONG ref_count;
    DWORD cookie;
    Win7IGlobalInterfaceTable *git;
};

static HRESULT STDMETHODCALLTYPE win7_agile_QueryInterface(
    Win7AgileRef *This, const GUID *riid, void **ppv
) {
    if (!ppv) {
        return E_POINTER;
    }
    if (!riid) {
        *ppv = NULL;
        return E_INVALIDARG;
    }
    if (guid_equals(riid, &WIN7_IID_IUnknown) ||
        guid_equals(riid, &WIN7_IID_IAgileReference) ||
        guid_equals(riid, &WIN7_IID_IAgileObject)) {
        InterlockedIncrement(&This->ref_count);
        *ppv = This;
        return S_OK;
    }
    *ppv = NULL;
    return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE win7_agile_AddRef(Win7AgileRef *This) {
    return (ULONG)InterlockedIncrement(&This->ref_count);
}

static ULONG STDMETHODCALLTYPE win7_agile_Release(Win7AgileRef *This) {
    LONG count = InterlockedDecrement(&This->ref_count);
    if (count == 0) {
        if (This->git) {
            if (This->cookie != 0) {
                This->git->lpVtbl->RevokeInterfaceFromGlobal(This->git, This->cookie);
            }
            This->git->lpVtbl->Release(This->git);
        }
        HeapFree(GetProcessHeap(), 0, This);
    }
    return (ULONG)count;
}

static HRESULT STDMETHODCALLTYPE win7_agile_Resolve(
    Win7AgileRef *This, const GUID *riid, void **ppvObjectReference
) {
    if (!ppvObjectReference) {
        return E_POINTER;
    }
    *ppvObjectReference = NULL;
    if (!riid || !This->git || This->cookie == 0) {
        return E_INVALIDARG;
    }
    return This->git->lpVtbl->GetInterfaceFromGlobal(
        This->git, This->cookie, riid, ppvObjectReference
    );
}

static const Win7IAgileReferenceVtbl g_win7_agile_vtbl = {
    win7_agile_QueryInterface,
    win7_agile_AddRef,
    win7_agile_Release,
    win7_agile_Resolve
};

static INIT_ONCE g_git_init = INIT_ONCE_STATIC_INIT;
static Win7IGlobalInterfaceTable *g_git_singleton = NULL;

static BOOL CALLBACK init_git_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    if (g_pfn_CoCreateInstance) {
        g_pfn_CoCreateInstance(
            &WIN7_CLSID_StdGlobalInterfaceTable,
            NULL,
            CLSCTX_INPROC_SERVER,
            &WIN7_IID_IGlobalInterfaceTable,
            (void **)&g_git_singleton
        );
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

HRESULT WINAPI win7_shim_RoGetAgileReference(
    DWORD options,
    const GUID *riid,
    PVOID pUnk,
    PVOID *ppAgileReference
) {
    DWORD cookie = 0;
    HRESULT hr;
    Win7AgileRef *obj;

    if (!ppAgileReference) {
        return E_POINTER;
    }
    *ppAgileReference = NULL;
    if (!riid || !pUnk) {
        return E_INVALIDARG;
    }

    InitOnceExecuteOnce(&g_ole_init, init_ole_cb, NULL, NULL);
    if (g_pfn_RoGetAgileRef) {
        return g_pfn_RoGetAgileRef(options, riid, pUnk, ppAgileReference);
    }

    InitOnceExecuteOnce(&g_git_init, init_git_cb, NULL, NULL);
    if (!g_git_singleton) {
        return E_NOINTERFACE;
    }

    hr = g_git_singleton->lpVtbl->RegisterInterfaceInGlobal(
        g_git_singleton, pUnk, riid, &cookie
    );
    if (FAILED(hr)) {
        return hr;
    }

    obj = (Win7AgileRef *)HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, sizeof(Win7AgileRef));
    if (!obj) {
        g_git_singleton->lpVtbl->RevokeInterfaceFromGlobal(g_git_singleton, cookie);
        return E_OUTOFMEMORY;
    }
    obj->lpVtbl = &g_win7_agile_vtbl;
    obj->ref_count = 1;
    obj->cookie = cookie;
    obj->git = g_git_singleton;
    g_git_singleton->lpVtbl->AddRef(g_git_singleton);

    *ppAgileReference = obj;
    return S_OK;
}

/* --- 5. EventSetInformation (replaces Win8/patched advapi32 import) --- */
typedef ULONG (WINAPI *PFN_EventSetInformation)(ULONGLONG, ULONG, PVOID, ULONG);
static INIT_ONCE g_etw_init = INIT_ONCE_STATIC_INIT;
static PFN_EventSetInformation g_pfn_etw_set = NULL;

static BOOL CALLBACK init_etw_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    HMODULE adv = GetModuleHandleW(L"advapi32.dll");
    if (adv) {
        g_pfn_etw_set = (PFN_EventSetInformation)GetProcAddress(adv, "EventSetInformation");
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

ULONG WINAPI win7_shim_EventSetInformation(
    ULONGLONG RegHandle,
    ULONG InformationClass,
    PVOID EventInformation,
    ULONG InformationLength
) {
    InitOnceExecuteOnce(&g_etw_init, init_etw_cb, NULL, NULL);
    if (g_pfn_etw_set) {
        return g_pfn_etw_set(RegHandle, InformationClass, EventInformation, InformationLength);
    }
    return ERROR_NOT_SUPPORTED;
}

/* --- 6. RoGetActivationFactory (WinRT stub on Win7) --- */
HRESULT WINAPI win7_shim_RoGetActivationFactory(PVOID activatableClassId, const GUID *iid, PVOID *factory) {
    (void)activatableClassId;
    (void)iid;
    if (factory) {
        *factory = NULL;
    }
    return (HRESULT)0x80040154L; /* REGDB_E_CLASSNOTREG */
}

/* --- 7. WebAuthN stubs (Win10 webauthn.dll absent on Win7) --- */
HRESULT WINAPI win7_shim_WebAuthNAuthenticatorGetAssertion(
    HWND hWnd,
    LPCWSTR pwszRpId,
    PVOID pWebAuthNClientData,
    PVOID pGetAssertionOptions,
    PVOID *ppAssertion
) {
    (void)hWnd;
    (void)pwszRpId;
    (void)pWebAuthNClientData;
    (void)pGetAssertionOptions;
    if (ppAssertion) {
        *ppAssertion = NULL;
    }
    return E_NOTIMPL;
}

VOID WINAPI win7_shim_WebAuthNFreeAssertion(PVOID pWebAuthNAssertion) {
    (void)pWebAuthNAssertion;
}

/*
 * The MSVC target used for this build does not set target_vendor="win7".
 * rustls-platform-verifier consequently passes the Win8 CERT_CHAIN_PARA
 * layout. On Win7 use the supported prefix and let CryptoAPI perform the
 * same chain, hostname and revocation checks as before.
 */
typedef LONG (WINAPI *PFN_RtlGetVersion)(OSVERSIONINFOW *);
typedef BOOL (WINAPI *PFN_CertGetCertificateChain)(
    HCERTCHAINENGINE, PCCERT_CONTEXT, LPFILETIME, HCERTSTORE,
    PCERT_CHAIN_PARA, DWORD, LPVOID, PCCERT_CHAIN_CONTEXT *
);

static INIT_ONCE g_chain_init = INIT_ONCE_STATIC_INIT;
static BOOL g_chain_uses_win7_layout;
static PFN_CertGetCertificateChain g_cert_get_chain;

static BOOL CALLBACK init_chain_shim(PINIT_ONCE once, PVOID param, PVOID *context) {
    OSVERSIONINFOW version = {0};
    PFN_RtlGetVersion get_version = (PFN_RtlGetVersion)GetProcAddress(
        GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
    HMODULE crypt = GetModuleHandleW(L"crypt32.dll");
    if (crypt) {
        g_cert_get_chain = (PFN_CertGetCertificateChain)GetProcAddress(
            crypt, "CertGetCertificateChain");
    }
    version.dwOSVersionInfoSize = sizeof(version);
    if (get_version && get_version(&version) == 0) {
        g_chain_uses_win7_layout =
            version.dwMajorVersion == 6 && version.dwMinorVersion == 1;
    }
    (void)once; (void)param; (void)context;
    return TRUE;
}

static BOOL WINAPI win7_shim_CertGetCertificateChain(
    HCERTCHAINENGINE engine, PCCERT_CONTEXT cert, LPFILETIME time,
    HCERTSTORE store, PCERT_CHAIN_PARA params, DWORD flags, LPVOID reserved,
    PCCERT_CHAIN_CONTEXT *chain
) {
    const DWORD win7_size = (DWORD)offsetof(CERT_CHAIN_PARA, pStrongSignPara);
    CERT_CHAIN_PARA legacy = {0};

    InitOnceExecuteOnce(&g_chain_init, init_chain_shim, NULL, NULL);
    if (!g_cert_get_chain) {
        SetLastError(ERROR_PROC_NOT_FOUND);
        return FALSE;
    }
    if (g_chain_uses_win7_layout && params && params->cbSize == sizeof(legacy) &&
        !params->pStrongSignPara && !params->dwStrongSignFlags) {
        CopyMemory(&legacy, params, win7_size);
        legacy.cbSize = win7_size;
        params = &legacy;
    }
    return g_cert_get_chain(engine, cert, time, store, params, flags, reserved, chain);
}

/* Export x64 COFF import thunks (`__imp_<Symbol>`) */
const void * __imp_CertGetCertificateChain = (const void *)&win7_shim_CertGetCertificateChain;
const void * __imp_ProcessPrng = (const void *)&win7_shim_ProcessPrng;
const void * __imp_GetSystemTimePreciseAsFileTime = (const void *)&win7_shim_GetSystemTimePreciseAsFileTime;
const void * __imp_WaitOnAddress = (const void *)&win7_shim_WaitOnAddress;
const void * __imp_WakeByAddressSingle = (const void *)&win7_shim_WakeByAddressSingle;
const void * __imp_WakeByAddressAll = (const void *)&win7_shim_WakeByAddressAll;
const void * __imp_CoTaskMemAlloc = (const void *)&win7_shim_CoTaskMemAlloc;
const void * __imp_CoTaskMemFree = (const void *)&win7_shim_CoTaskMemFree;
const void * __imp_CoCreateFreeThreadedMarshaler = (const void *)&win7_shim_CoCreateFreeThreadedMarshaler;
const void * __imp_CoIncrementMTAUsage = (const void *)&win7_shim_CoIncrementMTAUsage;
const void * __imp_RoGetAgileReference = (const void *)&win7_shim_RoGetAgileReference;
const void * __imp_EventSetInformation = (const void *)&win7_shim_EventSetInformation;
const void * __imp_RoGetActivationFactory = (const void *)&win7_shim_RoGetActivationFactory;
const void * __imp_WebAuthNAuthenticatorGetAssertion = (const void *)&win7_shim_WebAuthNAuthenticatorGetAssertion;
const void * __imp_WebAuthNFreeAssertion = (const void *)&win7_shim_WebAuthNFreeAssertion;
