#pragma once
// Minimal Windows API surface used by the offline host probe tests.
// The real build uses the Windows SDK; this stub only supports compiling
// ue_reflection.cpp with PROJECTR_SYNTAX_CHECK on Linux.

#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>

#ifndef __fastcall
#define __fastcall
#endif
#ifndef __stdcall
#define __stdcall
#endif
#ifndef __cdecl
#define __cdecl
#endif

using DWORD = unsigned long;
using WORD = unsigned short;
using BOOL = int;
using HMODULE = void*;
using LPCVOID = const void*;
using LPVOID = void*;
using SIZE_T = std::size_t;

constexpr DWORD PAGE_NOACCESS = 0x01;
constexpr DWORD PAGE_READONLY = 0x02;
constexpr DWORD PAGE_READWRITE = 0x04;
constexpr DWORD PAGE_WRITECOPY = 0x08;
constexpr DWORD PAGE_EXECUTE = 0x10;
constexpr DWORD PAGE_EXECUTE_READ = 0x20;
constexpr DWORD PAGE_EXECUTE_READWRITE = 0x40;
constexpr DWORD PAGE_EXECUTE_WRITECOPY = 0x80;
constexpr DWORD PAGE_GUARD = 0x100;
constexpr DWORD MEM_COMMIT = 0x1000;

constexpr WORD IMAGE_DOS_SIGNATURE = 0x5A4D;
constexpr DWORD IMAGE_NT_SIGNATURE = 0x00004550;

struct MEMORY_BASIC_INFORMATION {
    void* BaseAddress;
    void* AllocationBase;
    DWORD AllocationProtect;
    SIZE_T RegionSize;
    DWORD State;
    DWORD Protect;
    DWORD Type;
};

inline DWORD VirtualQuery(LPCVOID, MEMORY_BASIC_INFORMATION*, SIZE_T) { return 0; }
inline DWORD GetEnvironmentVariableA(const char* name, char* buffer, DWORD size) {
    if (!name) return 0;
    const char* value = std::getenv(name);
    if (!value) return 0;
    const size_t len = std::strlen(value);
    if (!buffer || size == 0) return static_cast<DWORD>(len + 1);
    if (size < len + 1) return static_cast<DWORD>(len + 1);
    std::memcpy(buffer, value, len + 1);
    return static_cast<DWORD>(len);
}
inline HMODULE GetModuleHandleW(const wchar_t*) { return nullptr; }

struct IMAGE_DOS_HEADER {
    WORD e_magic;
    WORD e_cblp;
    WORD e_cp;
    WORD e_crlc;
    WORD e_cparhdr;
    WORD e_minalloc;
    WORD e_maxalloc;
    WORD e_ss;
    WORD e_sp;
    WORD e_csum;
    WORD e_ip;
    WORD e_cs;
    WORD e_lfarlc;
    WORD e_ovno;
    WORD e_res[4];
    WORD e_oemid;
    WORD e_oeminfo;
    WORD e_res2[10];
    long e_lfanew;
};
using PIMAGE_DOS_HEADER = IMAGE_DOS_HEADER*;

struct IMAGE_FILE_HEADER {
    WORD Machine;
    WORD NumberOfSections;
    DWORD TimeDateStamp;
    DWORD PointerToSymbolTable;
    DWORD NumberOfSymbols;
    WORD SizeOfOptionalHeader;
    WORD Characteristics;
};

struct IMAGE_OPTIONAL_HEADER64 {
    WORD Magic;
    WORD Padding[0x37];
    DWORD SizeOfImage;
};

struct IMAGE_NT_HEADERS64 {
    DWORD Signature;
    IMAGE_FILE_HEADER FileHeader;
    IMAGE_OPTIONAL_HEADER64 OptionalHeader;
};
using PIMAGE_NT_HEADERS64 = IMAGE_NT_HEADERS64*;
