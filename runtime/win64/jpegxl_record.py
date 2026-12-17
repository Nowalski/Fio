"""Allowlisted, stable JPEG XL CMake build provenance for Windows packages."""
from pathlib import Path
import re

SCHEMA = "fio-jpegxl-cmake-build-v1"
RECORD = "jpegxl-config.json"
DISABLED = """
BUILD_TESTING PROVISION_DEPENDENCIES JPEGXL_ENABLE_TOOLS JPEGXL_ENABLE_DEVTOOLS
JPEGXL_ENABLE_FUZZERS JPEGXL_ENABLE_DOXYGEN JPEGXL_ENABLE_MANPAGES
JPEGXL_ENABLE_BENCHMARK JPEGXL_ENABLE_EXAMPLES JPEGXL_ENABLE_JNI JPEGXL_ENABLE_SJPEG
JPEGXL_ENABLE_OPENEXR JPEGXL_ENABLE_VIEWERS JPEGXL_ENABLE_PLUGINS
JPEGXL_ENABLE_TCMALLOC JPEGXL_ENABLE_TRANSCODE_JPEG JPEGXL_FORCE_SYSTEM_BROTLI
JPEGXL_FORCE_SYSTEM_HWY JPEGXL_FORCE_SYSTEM_LCMS2 JPEGXL_ENABLE_LTO
BROTLI_BUILD_TOOLS HWY_ENABLE_TESTS
""".split()
ENABLED = """
BUILD_SHARED_LIBS JPEGXL_ENABLE_SKCMS BROTLI_DISABLE_TESTS HWY_FORCE_STATIC_LIBS
""".split()
PROFILE = {
    "CMAKE_SYSTEM_NAME": "Windows",
    "CMAKE_SYSTEM_PROCESSOR": "x86_64",
    "CMAKE_GENERATOR": "Ninja",
    "CMAKE_BUILD_TYPE": "Release",
    "CMAKE_INSTALL_LIBDIR": "lib",
    "CMAKE_INSTALL_PREFIX": "/work/prefix",
    "CMAKE_C_COMPILER": "/usr/bin/x86_64-w64-mingw32-gcc-posix",
    "CMAKE_CXX_COMPILER": "/usr/bin/x86_64-w64-mingw32-g++-posix",
    "CMAKE_RC_COMPILER": "x86_64-w64-mingw32-windres",
    "CMAKE_C_COMPILER_AR": "x86_64-w64-mingw32-ar",
    "CMAKE_CXX_COMPILER_AR": "x86_64-w64-mingw32-ar",
    "CMAKE_C_FLAGS": "-O2 -pipe -fstack-protector-strong",
    "CMAKE_CXX_FLAGS": "-O2 -pipe -fstack-protector-strong",
    "CMAKE_C_FLAGS_RELEASE": "-O3 -DNDEBUG",
    "CMAKE_CXX_FLAGS_RELEASE": "-O3 -DNDEBUG",
    "CMAKE_SHARED_LINKER_FLAGS": "-L/work/prefix/lib -static-libgcc -static-libstdc++",
}
VERSION_KEYS = ["CMAKE_CACHE_MAJOR_VERSION", "CMAKE_CACHE_MINOR_VERSION", "CMAKE_CACHE_PATCH_VERSION"]

def read_cache(text):
    options = {}
    for entry in re.finditer(r"^([0-9A-Za-z_]+):([A-Z]+)=(.*)$", text, re.M):
        name, kind, value = entry.groups()
        if name in options:
            raise ValueError(f"Duplicate CMake cache field {name}.")
        options[name] = kind, value
    return options

def bool_option(text):
    if text.upper() in {"1", "ON", "YES", "TRUE"}:
        return True
    if text.upper() in {"0", "OFF", "NO", "FALSE"}:
        return False
    raise ValueError("Invalid known CMake boolean.")

def cmake_version(options):
    fields = [options.get(key, ("", ""))[1] for key in VERSION_KEYS]
    if not all(re.fullmatch(r"[0-9]{1,3}", x) for x in fields):
        raise ValueError("Missing CMake version.")
    return ".".join(fields)

def compiler(text, lang):
    names = [f"CMAKE_{lang}_COMPILER_{suffix}" for suffix in ("ID", "VERSION")]
    result = []
    for name in names:
        rows = re.findall(rf'^set\({name} "([^"\\\r\n]+)"\)$', text, re.M)
        if len(rows) != 1:
            raise ValueError(f"Missing compiler identity field {name}.")
        result.append(rows[0])
    if result[0] != "GNU" or not re.fullmatch(r"\d{1,3}(?:\.\d{1,3}){1,3}", result[1]):
        raise ValueError("Unexpected JPEG XL compiler identity.")
    return {"id": result[0], "version": result[1]}

def generate(cache_text, c_text, cxx_text):
    options = read_cache(cache_text)
    profile = {}
    for key, expected in PROFILE.items():
        value = options.get(key, ("", ""))[1]
        if value != expected:
            raise ValueError(f"Unreviewed JPEG XL build setting: {key}.")
        profile[key] = value.removeprefix("/usr/bin/").replace("/work/prefix", "$PREFIX")
    booleans = {}
    for expected, keys in [(False, DISABLED), (True, ENABLED)]:
        for key in keys:
            if key not in options or bool_option(options[key][1]) != expected:
                raise ValueError(f"Unreviewed JPEG XL build switch: {key}.")
            booleans[key] = expected
    # Include effective compile defaults such as SIMD targets without copying
    # raw host path fields, internal paths, environment or arbitrary values.
    for key, (kind, value) in options.items():
        if re.fullmatch(r"(JPEGXL|BROTLI|HWY)_[A-Z0-9_]+", key) and kind == "BOOL":
            booleans[key] = bool_option(value)
    return {
        "schema": SCHEMA,
        "cmake_version": cmake_version(options),
        "compilers": {"c": compiler(c_text, "C"), "cxx": compiler(cxx_text, "CXX")},
        "profile": profile,
        "switches": booleans,
    }

def from_build(build):
    cache = (build / "CMakeCache.txt").read_text(encoding="utf-8")
    toolchain = build / "CMakeFiles" / cmake_version(read_cache(cache))
    c = (toolchain / "CMakeCCompiler.cmake").read_text(encoding="utf-8")
    cxx = (toolchain / "CMakeCXXCompiler.cmake").read_text(encoding="utf-8")
    return generate(cache, c, cxx)
