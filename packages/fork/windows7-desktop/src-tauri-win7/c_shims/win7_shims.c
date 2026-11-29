/*
 * Windows 7 SP1 x64 (NT 6.1) Native Import Compatibility Shims.
 *
 * Compiled with `_WIN32_WINNT = 0x0601` so this translation unit only calls genuine
 * Windows 7 SP1 kernel32 / advapi32 / ole32 primitives, while exporting `__imp_*`
 * pointers that satisfy Rust 1.94 `std`, `tokio`, `parking_lot`, `tracing`, and
 * unused Win10 Passkey/WinRT plugin imports without emitting Win8/Win10 PE imports.
 */
#define _WIN32_WINNT 0x0601
#define WINVER 0x0601
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <objbase.h>
#include <stdint.h>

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
    /* Multiple addresses can share a hash bucket; wake all waiters in this bucket so no wake is lost. */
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

/* --- 4. CoIncrementMTAUsage (replaces Win8 ole32 import) --- */
typedef HRESULT (WINAPI *PFN_CoIncrementMTAUsage)(PVOID *pCookie);
static INIT_ONCE g_mta_init = INIT_ONCE_STATIC_INIT;
static PFN_CoIncrementMTAUsage g_pfn_co_mta = NULL;

static DWORD WINAPI win7_mta_keepalive_thread(LPVOID param) {
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HANDLE ready_ev = (HANDLE)param;
    if (ready_ev) {
        SetEvent(ready_ev);
    }
    if (SUCCEEDED(hr)) {
        Sleep(INFINITE);
    }
    return 0;
}

static BOOL CALLBACK init_mta_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    HMODULE ole = GetModuleHandleW(L"ole32.dll");
    if (!ole) {
        ole = LoadLibraryW(L"ole32.dll");
    }
    if (ole) {
        g_pfn_co_mta = (PFN_CoIncrementMTAUsage)GetProcAddress(ole, "CoIncrementMTAUsage");
    }
    if (!g_pfn_co_mta) {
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
    }
    (void)once; (void)param; (void)ctx;
    return TRUE;
}

HRESULT WINAPI win7_shim_CoIncrementMTAUsage(PVOID *pCookie) {
    if (!pCookie) {
        return E_INVALIDARG;
    }
    InitOnceExecuteOnce(&g_mta_init, init_mta_cb, NULL, NULL);
    if (g_pfn_co_mta) {
        return g_pfn_co_mta(pCookie);
    }
    *pCookie = (PVOID)(uintptr_t)1;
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
HRESULT WINAPI win7_shim_RoGetActivationFactory(PVOID activatableClassId, REFIID iid, PVOID *factory) {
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

/* Export x64 COFF import thunks (`__imp_<Symbol>`) */
const void * __imp_ProcessPrng = (const void *)&win7_shim_ProcessPrng;
const void * __imp_GetSystemTimePreciseAsFileTime = (const void *)&win7_shim_GetSystemTimePreciseAsFileTime;
const void * __imp_WaitOnAddress = (const void *)&win7_shim_WaitOnAddress;
const void * __imp_WakeByAddressSingle = (const void *)&win7_shim_WakeByAddressSingle;
const void * __imp_WakeByAddressAll = (const void *)&win7_shim_WakeByAddressAll;
const void * __imp_CoIncrementMTAUsage = (const void *)&win7_shim_CoIncrementMTAUsage;
const void * __imp_EventSetInformation = (const void *)&win7_shim_EventSetInformation;
const void * __imp_RoGetActivationFactory = (const void *)&win7_shim_RoGetActivationFactory;
const void * __imp_WebAuthNAuthenticatorGetAssertion = (const void *)&win7_shim_WebAuthNAuthenticatorGetAssertion;
const void * __imp_WebAuthNFreeAssertion = (const void *)&win7_shim_WebAuthNFreeAssertion;
