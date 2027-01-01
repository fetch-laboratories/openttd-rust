# Native targets only: enabling Rust must never silently select the C++ fallback.
if(CMAKE_CROSSCOMPILING OR NOT CMAKE_HOST_SYSTEM_NAME STREQUAL CMAKE_SYSTEM_NAME)
    message(FATAL_ERROR "The Rust build requires a supported native target")
endif()
find_program(CARGO_EXECUTABLE cargo REQUIRED)
find_program(RUSTC_EXECUTABLE rustc REQUIRED)
execute_process(COMMAND "${RUSTC_EXECUTABLE}" -vV WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    OUTPUT_VARIABLE RUST_VERSION RESULT_VARIABLE RUST_RESULT)
file(READ "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" RUST_TOOLCHAIN)
string(REGEX MATCH "channel = \"([^\"]+)\"" _ "${RUST_TOOLCHAIN}")
set(RUST_PIN "${CMAKE_MATCH_1}")
string(REGEX MATCH "release: ([^\r\n]+)" _ "${RUST_VERSION}")
if(NOT RUST_RESULT EQUAL 0 OR NOT CMAKE_MATCH_1 STREQUAL RUST_PIN)
    message(FATAL_ERROR "Rust compiler must match rust-toolchain.toml (${RUST_PIN})")
endif()
string(REGEX MATCH "host: ([^\r\n]+)" _ "${RUST_VERSION}")
set(RUST_HOST "${CMAKE_MATCH_1}")
set(RUST_TARGET "${RUST_HOST}")
set(RUST_REQUIRED_POINTER_BYTES 8)
set(RUST_CRT native-default)
set(RUST_EFFECTIVE_FLAGS "")
set(RUST_ARCHIVE_NAME libopenttd_gui.a)
set(RUST_BUILD_ENV "CARGO_TARGET_DIR=${CMAKE_BINARY_DIR}/cargo" "RUSTC=${RUSTC_EXECUTABLE}")
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    if(RUST_HOST STREQUAL "x86_64-unknown-linux-gnu")
        set(RUST_ARCH_CHECK "defined(__x86_64__)")
    elseif(RUST_HOST STREQUAL "aarch64-unknown-linux-gnu")
        set(RUST_ARCH_CHECK "defined(__aarch64__)")
    else()
        message(FATAL_ERROR "Unsupported native Linux Rust host: ${RUST_HOST}")
    endif()
    set(RUST_PLATFORM_CHECK "defined(__linux__) && defined(__GLIBC__)")
    set(RUST_CHECK_HEADERS "#include <features.h>")
elseif(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # WindowsRust selected CRT and x64 before target creation; compiler macros
    # below validate that target.
    if(NOT RUST_HOST STREQUAL "x86_64-pc-windows-msvc")
        message(FATAL_ERROR "Windows Rust requires an x86_64 Windows MSVC Rust host; 32-bit Windows is unsupported")
    endif()
    set(RUST_TARGET "${RUST_WINDOWS_TARGET}")
    set(RUST_REQUIRED_POINTER_BYTES 8)
    set(RUST_ARCH_CHECK "${RUST_WINDOWS_ARCH_CHECK}")
    set(RUST_PLATFORM_CHECK "defined(_WIN32) && defined(_MSC_VER) && _MSC_VER >= 1930 && _MSC_VER < 1950")
    set(RUST_CHECK_HEADERS "")
    set(RUST_ARCHIVE_NAME openttd_gui.lib)
    set(RUST_CRT static-release)
    set(RUST_EFFECTIVE_FLAGS -C target-feature=+crt-static)
    string(TOUPPER "${RUST_TARGET}" RUST_WINDOWS_TARGET_ENV)
    string(REPLACE "-" "_" RUST_WINDOWS_TARGET_ENV "${RUST_WINDOWS_TARGET_ENV}")
    # Keep one known target/CRT configuration; do not silently replace user flags.
    foreach(RUST_CONFLICT CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER
            "CARGO_TARGET_${RUST_WINDOWS_TARGET_ENV}_RUSTFLAGS" "CARGO_TARGET_${RUST_WINDOWS_TARGET_ENV}_LINKER")
        if(DEFINED ENV{${RUST_CONFLICT}} AND NOT "$ENV{${RUST_CONFLICT}}" STREQUAL "")
            message(FATAL_ERROR "Windows Rust refuses unvalidated ${RUST_CONFLICT} overrides")
        endif()
    endforeach()
    string(STRIP "$ENV{RUSTFLAGS}" RUST_USER_FLAGS)
    if(RUST_USER_FLAGS AND NOT RUST_USER_FLAGS STREQUAL "-C target-feature=+crt-static" AND
       NOT RUST_USER_FLAGS STREQUAL "-Ctarget-feature=+crt-static")
        message(FATAL_ERROR "Windows Rust requires RUSTFLAGS=-C target-feature=+crt-static; contradictory or unvalidated flags are unsupported")
    endif()
    if(DEFINED ENV{CARGO_PROFILE_RELEASE_PANIC} AND NOT "$ENV{CARGO_PROFILE_RELEASE_PANIC}" STREQUAL "abort")
        message(FATAL_ERROR "Windows Rust requires release panic=abort")
    endif()
    if(DEFINED ENV{CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS} AND NOT "$ENV{CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS}" STREQUAL "true")
        message(FATAL_ERROR "Windows Rust requires release overflow checks")
    endif()
    list(APPEND RUST_BUILD_ENV "RUSTFLAGS=-C target-feature=+crt-static" "--unset=CARGO_ENCODED_RUSTFLAGS")
else()
    message(FATAL_ERROR "The Rust build supports native GNU/Linux and validated Windows MSVC only")
endif()
include(CheckCXXSourceCompiles)
unset(RUST_CXX_TARGET_MATCHES CACHE)
check_cxx_source_compiles("${RUST_CHECK_HEADERS}\n#if !(${RUST_ARCH_CHECK} && ${RUST_PLATFORM_CHECK})\n#error Rust/C++ target mismatch\n#endif\nstatic_assert(sizeof(void *) == ${RUST_REQUIRED_POINTER_BYTES});\nint main() { return 0; }" RUST_CXX_TARGET_MATCHES)
if(NOT RUST_CXX_TARGET_MATCHES OR NOT CMAKE_SIZEOF_VOID_P EQUAL RUST_REQUIRED_POINTER_BYTES)
    message(FATAL_ERROR "Configured C++ architecture/platform/pointer width does not match Rust target ${RUST_TARGET} (host ${RUST_HOST})")
endif()
set(RUST_TARGET "${RUST_TARGET}" CACHE INTERNAL "Validated native Rust target" FORCE)
set(RUST_TARGET_DIR "${CMAKE_BINARY_DIR}/cargo" CACHE INTERNAL "Cargo artifacts" FORCE)
set(RUST_ARCHIVE "${RUST_TARGET_DIR}/${RUST_TARGET}/release/${RUST_ARCHIVE_NAME}" CACHE INTERNAL "Shared Rust archive" FORCE)
set(RUST_HOST "${RUST_HOST}" CACHE INTERNAL "Pinned Rust compiler host" FORCE)
set(RUST_CRT "${RUST_CRT}" CACHE INTERNAL "Validated native CRT policy" FORCE)
set(RUST_EFFECTIVE_FLAGS "${RUST_EFFECTIVE_FLAGS}" CACHE INTERNAL "Direct rustc and Cargo target flags" FORCE)
set(RUST_PLATFORM "${CMAKE_SYSTEM_NAME}" CACHE INTERNAL "Validated C++ platform" FORCE)
set(RUST_POINTER_WIDTH "${CMAKE_SIZEOF_VOID_P}" CACHE INTERNAL "Validated C++ pointer bytes" FORCE)
file(WRITE "${CMAKE_BINARY_DIR}/rust-toolchain.txt" "${RUST_VERSION}\ntarget=${RUST_TARGET}\ncrt=${RUST_CRT}\nflags=${RUST_EFFECTIVE_FLAGS}\npointer_bytes=${RUST_POINTER_WIDTH}\n")
# Makefiles do not track command-line/environment changes as output dependencies.
# Generate a content-stable configuration file and invalidate the release crate
# only when its effective configuration changes.
set(RUST_CONFIGURATION "compiler=${RUSTC_EXECUTABLE}\ncargo=${CARGO_EXECUTABLE}\n${RUST_VERSION}target=${RUST_TARGET}\ncrt=${RUST_CRT}\nflags=${RUST_EFFECTIVE_FLAGS}\n")
# Native _DEBUG is a build-time choice in Rust too: Debug selects the original
# TileAdd's coordinate reconstruction and assertions (map.cpp). services_ffi.h
# rejects a translation unit whose _DEBUG differs from the archive's feature.
set(RUST_FEATURES "")
if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    list(APPEND RUST_FEATURES "native-debug")
    add_compile_definitions(OPENTTD_RUST_NATIVE_DEBUG)
endif()
# So is the game's assert policy (!NDEBUG || WITH_ASSERT, from OPTION_USE_ASSERTS):
# native_assert! evaluates its predicate only under native-assert. services.cpp
# rejects a game whose policy differs from the archive's feature.
if(OPTION_USE_ASSERTS)
    list(APPEND RUST_FEATURES "native-assert")
    add_compile_definitions(OPENTTD_RUST_NATIVE_ASSERT)
endif()
# And whether it calls ICU (WITH_ICU_I18N): icu.rs binds the symbols of the installed library,
# which end in its major version. services.cpp rejects a game that differs from the feature.
if(ICU_i18n_FOUND)
    list(APPEND RUST_FEATURES "icu-i18n")
    add_compile_definitions(OPENTTD_RUST_ICU_I18N)
    unset(RUST_ICU_VERSION_HEADER CACHE)
    find_file(RUST_ICU_VERSION_HEADER unicode/uvernum.h HINTS ${ICU_i18n_INCLUDE_DIRS} ${ICU_uc_INCLUDE_DIRS} REQUIRED)
    file(STRINGS "${RUST_ICU_VERSION_HEADER}" RUST_ICU_SUFFIX REGEX "^#define U_ICU_VERSION_SUFFIX ")
    string(REGEX REPLACE "^#define U_ICU_VERSION_SUFFIX +" "" RUST_ICU_SUFFIX "${RUST_ICU_SUFFIX}")
    if(NOT RUST_ICU_SUFFIX MATCHES "^_[0-9]+$")
        message(FATAL_ERROR "Cannot read ICU's version suffix from ${RUST_ICU_VERSION_HEADER}")
    endif()
    list(APPEND RUST_BUILD_ENV "OPENTTD_ICU_SUFFIX=${RUST_ICU_SUFFIX}")
    string(APPEND RUST_CONFIGURATION "icu=${RUST_ICU_SUFFIX}\n")
endif()
# And whether it calls FreeType, Fontconfig and HarfBuzz. services.cpp rejects a game that differs.
if(Freetype_FOUND)
    list(APPEND RUST_FEATURES "freetype")
    add_compile_definitions(OPENTTD_RUST_FREETYPE)
endif()
if(Fontconfig_FOUND)
    list(APPEND RUST_FEATURES "fontconfig")
    add_compile_definitions(OPENTTD_RUST_FONTCONFIG)
endif()
if(Harfbuzz_FOUND)
    list(APPEND RUST_FEATURES "harfbuzz-library")
endif()
if(Harfbuzz_FOUND AND Freetype_FOUND AND ICU_i18n_FOUND)
    list(APPEND RUST_FEATURES "harfbuzz")
    add_compile_definitions(OPENTTD_RUST_HARFBUZZ)
endif()
# And whether its sound and music drivers call SDL2, FluidSynth and Allegro. services.cpp rejects a
# game that differs.
if(SDL2_FOUND)
    list(APPEND RUST_FEATURES "sdl2")
    add_compile_definitions(OPENTTD_RUST_SDL2)
    # SDL_VERSION_ATLEAST(2, 18, 0) in sdl2_v.rs is a header-version choice, like Allegro's.
    set(RUST_SDL2_INCLUDE_HINTS ${SDL2_INCLUDE_DIR} ${SDL2_INCLUDE_DIRS})
    if(TARGET SDL2::SDL2)
        get_target_property(RUST_SDL2_TARGET_INCLUDES SDL2::SDL2 INTERFACE_INCLUDE_DIRECTORIES)
        if(RUST_SDL2_TARGET_INCLUDES)
            list(APPEND RUST_SDL2_INCLUDE_HINTS ${RUST_SDL2_TARGET_INCLUDES})
        endif()
    endif()
    unset(RUST_SDL2_VERSION_HEADER CACHE)
    find_file(RUST_SDL2_VERSION_HEADER SDL_version.h HINTS ${RUST_SDL2_INCLUDE_HINTS} PATH_SUFFIXES SDL2 REQUIRED)
    set(RUST_SDL2_VERSION 0)
    foreach(RUST_SDL2_PART SDL_MAJOR_VERSION SDL_MINOR_VERSION SDL_PATCHLEVEL)
        file(STRINGS "${RUST_SDL2_VERSION_HEADER}" RUST_SDL2_LINE REGEX "^#define ${RUST_SDL2_PART} ")
        if(NOT RUST_SDL2_LINE MATCHES "^#define ${RUST_SDL2_PART} +([0-9]+)")
            message(FATAL_ERROR "Cannot read ${RUST_SDL2_PART} from ${RUST_SDL2_VERSION_HEADER}")
        endif()
        math(EXPR RUST_SDL2_VERSION "(${RUST_SDL2_VERSION} << 8) | ${CMAKE_MATCH_1}")
    endforeach()
    list(APPEND RUST_BUILD_ENV "OPENTTD_SDL2_VERSION=${RUST_SDL2_VERSION}")
    string(APPEND RUST_CONFIGURATION "sdl2=${RUST_SDL2_VERSION}\n")
    unset(RUST_SDL2_HINTS_HEADER CACHE)
    find_file(RUST_SDL2_HINTS_HEADER SDL_hints.h HINTS ${RUST_SDL2_INCLUDE_HINTS} PATH_SUFFIXES SDL2 REQUIRED)
    foreach(RUST_SDL2_HINT APP_NAME MOUSE_AUTO_CAPTURE)
        file(STRINGS "${RUST_SDL2_HINTS_HEADER}" RUST_SDL2_HINT_LINE REGEX "^#define SDL_HINT_${RUST_SDL2_HINT}[ \t]")
        if(RUST_SDL2_HINT_LINE)
            set(RUST_SDL2_HAS_HINT_${RUST_SDL2_HINT} 1)
        else()
            set(RUST_SDL2_HAS_HINT_${RUST_SDL2_HINT} 0)
        endif()
        list(APPEND RUST_BUILD_ENV "OPENTTD_SDL2_HAS_HINT_${RUST_SDL2_HINT}=${RUST_SDL2_HAS_HINT_${RUST_SDL2_HINT}}")
        string(APPEND RUST_CONFIGURATION "sdl2_hint_${RUST_SDL2_HINT}=${RUST_SDL2_HAS_HINT_${RUST_SDL2_HINT}}\n")
    endforeach()
endif()
# And whether its video drivers have OpenGL. services.cpp rejects a game that differs.
if(OPENGL_FOUND)
    list(APPEND RUST_FEATURES "opengl")
    add_compile_definitions(OPENTTD_RUST_OPENGL)
endif()
# And whether SSE blitters are enabled (WITH_SSE from find_package(SSE)).
if(SSE_FOUND)
    list(APPEND RUST_BUILD_ENV "OPENTTD_SSE=1")
    string(APPEND RUST_CONFIGURATION "sse=1\n")
else()
    list(APPEND RUST_BUILD_ENV "OPENTTD_SSE=0")
    string(APPEND RUST_CONFIGURATION "sse=0\n")
endif()
if(Fluidsynth_FOUND)
    list(APPEND RUST_FEATURES "fluidsynth")
    add_compile_definitions(OPENTTD_RUST_FLUIDSYNTH)
endif()
if(Allegro_FOUND)
    list(APPEND RUST_FEATURES "allegro")
    add_compile_definitions(OPENTTD_RUST_ALLEGRO)
    # Allegro compares the version of the header that a program is built with to its own.
    unset(RUST_ALLEGRO_VERSION_HEADER CACHE)
    find_file(RUST_ALLEGRO_VERSION_HEADER allegro/base.h PATHS ${Allegro_INCLUDE_DIRS} REQUIRED NO_DEFAULT_PATH)
    set(RUST_ALLEGRO_VERSION 0)
    foreach(RUST_ALLEGRO_PART VERSION SUB_VERSION WIP_VERSION)
        file(STRINGS "${RUST_ALLEGRO_VERSION_HEADER}" RUST_ALLEGRO_LINE REGEX "^#define ALLEGRO_${RUST_ALLEGRO_PART} ")
        if(NOT RUST_ALLEGRO_LINE MATCHES "^#define ALLEGRO_${RUST_ALLEGRO_PART} +([0-9]+)")
            message(FATAL_ERROR "Cannot read ALLEGRO_${RUST_ALLEGRO_PART} from ${RUST_ALLEGRO_VERSION_HEADER}")
        endif()
        math(EXPR RUST_ALLEGRO_VERSION "(${RUST_ALLEGRO_VERSION} << 8) | ${CMAKE_MATCH_1}")
    endforeach()
    list(APPEND RUST_BUILD_ENV "OPENTTD_ALLEGRO_VERSION=${RUST_ALLEGRO_VERSION}")
    string(APPEND RUST_CONFIGURATION "allegro=${RUST_ALLEGRO_VERSION}\n")
endif()
# And the name of the XAudio2 library of the Windows SDK, without which xaudio2_s.rs registers no driver.
if(XAUDIO2_FOUND)
    if(NOT XAUDIO2_DLL)
        message(FATAL_ERROR "XAudio2 was found without the name of its library")
    endif()
    list(APPEND RUST_BUILD_ENV "OPENTTD_XAUDIO2_DLL=${XAUDIO2_DLL}")
    string(APPEND RUST_CONFIGURATION "xaudio2=${XAUDIO2_DLL}\n")
endif()
# And whether soundloader/opus.rs calls the installed opusfile library.
if(OpusFile_FOUND)
    list(APPEND RUST_FEATURES "opusfile")
endif()
# And whether it has libcurl, which http_curl.rs calls.
if(CURL_FOUND)
    list(APPEND RUST_FEATURES "curl")
elseif(NOT OPTION_TOOLS_ONLY AND NOT WIN32)
    message(WARNING "CURL not found; compiling OpenTTD without CURL is strongly discouraged")
endif()
# And whether it has liblzma (WITH_LIBLZMA) and LZO, which lzma.rs and lzo.rs call. services.cpp
# rejects a game that differs in the first.
if(LIBLZMA_FOUND)
    list(APPEND RUST_FEATURES "liblzma")
    add_compile_definitions(OPENTTD_RUST_LIBLZMA)
endif()
if(LZO_FOUND)
    list(APPEND RUST_FEATURES "lzo")
endif()
# And whether it has zlib (WITH_ZLIB), which zlib.rs calls. services.cpp rejects a game that differs.
if(ZLIB_FOUND)
    list(APPEND RUST_FEATURES "zlib")
    add_compile_definitions(OPENTTD_RUST_ZLIB)
endif()
# And whether it has Breakpad, which crashlog/breakpad.rs calls on Linux x86-64.
if(unofficial-breakpad_FOUND AND RUST_HOST STREQUAL "x86_64-unknown-linux-gnu")
    list(APPEND RUST_FEATURES "breakpad")
endif()
# Local builds compile the crate once: the game links the archive that also holds the native
# oracles, which add code only. CI and instruction builds keep a game archive without them.
set(RUST_SHARED_TEST_ARCHIVE OFF)
if(OPTION_RUST_SHARED_TEST_ARCHIVE AND NOT OPTION_TOOLS_ONLY)
    set(RUST_SHARED_TEST_ARCHIVE ON)
    list(APPEND RUST_FEATURES "native-test-support")
endif()
# The archive is that of openttd-gui, whose features enable those of openttd-kernels.
list(TRANSFORM RUST_FEATURES PREPEND "openttd-kernels/")
list(TRANSFORM RUST_FEATURES REPLACE "^openttd-kernels/native-debug$" "native-debug")
list(TRANSFORM RUST_FEATURES REPLACE "^openttd-kernels/freetype$" "freetype")
string(REPLACE ";" "," RUST_FEATURES "${RUST_FEATURES}")
if(RUST_FEATURES)
    string(APPEND RUST_CONFIGURATION "features=${RUST_FEATURES}\n")
endif()
string(TOUPPER "${RUST_TARGET}" RUST_TARGET_ENV)
string(REPLACE "-" "_" RUST_TARGET_ENV "${RUST_TARGET_ENV}")
if(OPTION_DEDICATED)
    # The [pre-amble] conditions of the setting tables read it.
    list(APPEND RUST_BUILD_ENV "OPENTTD_DEDICATED=1")
    string(APPEND RUST_CONFIGURATION "dedicated\n")
endif()
if(OPTION_SURVEY_KEY)
    list(APPEND RUST_BUILD_ENV "OPENTTD_SURVEY_KEY=${OPTION_SURVEY_KEY}")
    string(APPEND RUST_CONFIGURATION "survey_key=set\n")
else()
    list(APPEND RUST_BUILD_ENV "OPENTTD_SURVEY_KEY=")
    string(APPEND RUST_CONFIGURATION "survey_key=unset\n")
endif()
if(CMAKE_CXX_FLAGS MATCHES "(^|[ \t])-fsanitize=([^ \t]*,)?thread(,|$|[ \t])")
    # VideoMutex calls __tsan_acquire / __tsan_release so TSan sees Rust locks around C++ state.
    list(APPEND RUST_BUILD_ENV "OPENTTD_TSAN=1")
    string(APPEND RUST_CONFIGURATION "tsan\n")
endif()
set(RUST_CONFIGURATION_ENV RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTC_WRAPPER
    RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_RUSTFLAGS
    "CARGO_TARGET_${RUST_TARGET_ENV}_RUSTFLAGS" "CARGO_TARGET_${RUST_TARGET_ENV}_LINKER"
    CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_DEBUG
    CARGO_PROFILE_RELEASE_STRIP CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS
    CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS CARGO_PROFILE_RELEASE_LTO
    CARGO_PROFILE_RELEASE_PANIC CARGO_PROFILE_RELEASE_INCREMENTAL
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS)
foreach(RUST_ENV IN LISTS RUST_CONFIGURATION_ENV)
    if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND RUST_ENV STREQUAL "RUSTFLAGS")
        string(APPEND RUST_CONFIGURATION "RUSTFLAGS=-C target-feature=+crt-static\n")
        continue()
    endif()
    if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND RUST_ENV STREQUAL "CARGO_ENCODED_RUSTFLAGS")
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=<unset>\n")
        list(APPEND RUST_BUILD_ENV "--unset=${RUST_ENV}")
        continue()
    endif()
    if(DEFINED ENV{${RUST_ENV}})
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=$ENV{${RUST_ENV}}\n")
        list(APPEND RUST_BUILD_ENV "${RUST_ENV}=$ENV{${RUST_ENV}}")
    else()
        string(APPEND RUST_CONFIGURATION "${RUST_ENV}=<unset>\n")
        list(APPEND RUST_BUILD_ENV "--unset=${RUST_ENV}")
    endif()
endforeach()
set(RUST_PREVIOUS_CONFIGURATION "")
if(EXISTS "${CMAKE_BINARY_DIR}/rust-build-configuration.txt")
    file(READ "${CMAKE_BINARY_DIR}/rust-build-configuration.txt" RUST_PREVIOUS_CONFIGURATION)
endif()
if(NOT RUST_CONFIGURATION STREQUAL RUST_PREVIOUS_CONFIGURATION)
    file(WRITE "${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "${RUST_CONFIGURATION}")
endif()
file(GLOB_RECURSE RUST_MANIFEST_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/Cargo.toml")
file(GLOB RUST_BUILD_SCRIPT_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/build.rs")
file(GLOB_RECURSE RUST_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*.rs" "${CMAKE_SOURCE_DIR}/rust/*/Cargo.toml")
# openttd-kernels' build script derives table::strings from the master language file.
set(RUST_MASTER_LANG_FILE "${CMAKE_SOURCE_DIR}/src/lang/english.txt")
# And table::settings from the setting tables.
file(GLOB RUST_SETTING_TABLES CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/table/settings/*.ini")
# Track only manifest/toolchain/build-script files as configure dependencies; content edits
# to .rs files trigger the build-time custom commands without a full CMake reconfigure.
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${RUST_MANIFEST_INPUTS} ${RUST_BUILD_SCRIPT_INPUTS}
    "${RUST_MASTER_LANG_FILE}" "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake")
set(RUST_NATIVE_LIBS_LOG "${CMAKE_BINARY_DIR}/rust-native-libs.log")
set(RUST_NATIVE_LIBS_DIGEST_FILE "${CMAKE_BINARY_DIR}/rust-native-libs.digest")
set(RUST_NATIVE_LIBS_INPUTS
    "${CMAKE_BINARY_DIR}/rust-build-configuration.txt"
    "${CMAKE_SOURCE_DIR}/Cargo.toml"
    "${CMAKE_SOURCE_DIR}/Cargo.lock"
    "${CMAKE_SOURCE_DIR}/rust-toolchain.toml"
    "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
    ${RUST_MANIFEST_INPUTS}
    ${RUST_BUILD_SCRIPT_INPUTS})
list(SORT RUST_NATIVE_LIBS_INPUTS)
set(RUST_NATIVE_LIBS_DIGEST_TEXT "")
foreach(RUST_DIGEST_INPUT IN LISTS RUST_NATIVE_LIBS_INPUTS)
    file(SHA256 "${RUST_DIGEST_INPUT}" RUST_INPUT_HASH)
    string(APPEND RUST_NATIVE_LIBS_DIGEST_TEXT "${RUST_DIGEST_INPUT}=${RUST_INPUT_HASH}\n")
endforeach()
string(SHA256 RUST_NATIVE_LIBS_DIGEST "${RUST_NATIVE_LIBS_DIGEST_TEXT}")
set(RUST_PREVIOUS_NATIVE_LIBS_DIGEST "")
if(EXISTS "${RUST_NATIVE_LIBS_DIGEST_FILE}")
    file(READ "${RUST_NATIVE_LIBS_DIGEST_FILE}" RUST_PREVIOUS_NATIVE_LIBS_DIGEST)
endif()
if(NOT EXISTS "${RUST_NATIVE_LIBS_LOG}" OR NOT RUST_NATIVE_LIBS_DIGEST STREQUAL RUST_PREVIOUS_NATIVE_LIBS_DIGEST)
    # Build the real crate once so dependency-added native libraries participate in linkage.
    execute_process(COMMAND "${CMAKE_COMMAND}" -E env ${RUST_BUILD_ENV} "${CMAKE_COMMAND}"
        "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
        "-DLOG=${CMAKE_BINARY_DIR}/rust-build.log"
        "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "-DFEATURES=${RUST_FEATURES}"
        -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}" RESULT_VARIABLE RUST_RESULT)
    if(NOT RUST_RESULT EQUAL 0)
        message(FATAL_ERROR "Cannot obtain native static libraries for ${RUST_TARGET}; see rust-build.log")
    endif()
    file(READ "${CMAKE_BINARY_DIR}/rust-build.log" RUST_LIB_OUTPUT)
    file(WRITE "${RUST_NATIVE_LIBS_LOG}" "${RUST_LIB_OUTPUT}")
    file(WRITE "${RUST_NATIVE_LIBS_DIGEST_FILE}" "${RUST_NATIVE_LIBS_DIGEST}")
else()
    file(READ "${RUST_NATIVE_LIBS_LOG}" RUST_LIB_OUTPUT)
endif()
string(REGEX MATCH "native-static-libs:([^\r\n]*)" RUST_NATIVE_LINE "${RUST_LIB_OUTPUT}")
string(STRIP "${CMAKE_MATCH_1}" CMAKE_MATCH_1)
if(NOT RUST_NATIVE_LINE OR NOT CMAKE_MATCH_1)
    message(FATAL_ERROR "Cannot obtain native static libraries for ${RUST_TARGET}; see rust-native-libs.log")
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    separate_arguments(RUST_NATIVE_LIBS WINDOWS_COMMAND "${CMAKE_MATCH_1}")
else()
    separate_arguments(RUST_NATIVE_LIBS UNIX_COMMAND "${CMAKE_MATCH_1}")
endif()
set(RUST_NATIVE_LIBS "${RUST_NATIVE_LIBS}" CACHE INTERNAL "Pinned Rust native link flags" FORCE)
add_custom_command(OUTPUT "${RUST_ARCHIVE}"
    COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "${CMAKE_COMMAND}"
        "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
        "-DLOG=${CMAKE_BINARY_DIR}/rust-build.log"
        "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-build-configuration.txt" "-DFEATURES=${RUST_FEATURES}"
        -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS ${RUST_INPUTS} "${RUST_MASTER_LANG_FILE}" ${RUST_SETTING_TABLES} "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
        "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
        "${CMAKE_BINARY_DIR}/rust-build-configuration.txt"
    COMMENT "Building shared Rust algorithms for ${RUST_TARGET}" VERBATIM)
add_custom_target(openttd_rust_build DEPENDS "${RUST_ARCHIVE}")
if(OPTION_TOOLS_ONLY)
    # No program of a generators-only build links the archive; its checks still read it.
    add_dependencies(tools openttd_rust_build)
endif()
add_library(openttd_rust STATIC IMPORTED)
set_target_properties(openttd_rust PROPERTIES IMPORTED_LOCATION "${RUST_ARCHIVE}")
add_dependencies(openttd_rust openttd_rust_build)
# The libraries that only the archive calls, as CMake found them. The archive's own -l options for
# them go: a library outside the linker's folders would not be found, or another copy would.
list(REMOVE_ITEM RUST_NATIVE_LIBS -lcurl -llzo2)
if(LZO_FOUND)
    # Its find module defines no target. On Windows vcpkg's library is on no search path.
    target_link_libraries(openttd_rust INTERFACE ${LZO_LIBRARIES})
endif()
if(CURL_FOUND)
    # A curl that brings its own package may name this target alone.
    target_link_libraries(openttd_rust INTERFACE CURL::libcurl)
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # rustc includes /defaultlib:libcmt among native dependencies. A slash-prefixed
    # token is a linker option, not an absolute file dependency. Keep the complete
    # Windows-decoded argument sequence in one SHELL group to retain duplicates
    # and order; quote each argument for CMake's UNIX_COMMAND SHELL parser only.
    set(RUST_NATIVE_OPTIONS "")
    foreach(RUST_LIB IN LISTS RUST_NATIVE_LIBS)
        string(REPLACE "'" "'\\''" RUST_QUOTED_LIB "${RUST_LIB}")
        string(APPEND RUST_NATIVE_OPTIONS " '${RUST_QUOTED_LIB}'")
    endforeach()
    target_link_options(openttd_rust INTERFACE "SHELL:${RUST_NATIVE_OPTIONS}")
else()
    foreach(RUST_LIB IN LISTS RUST_NATIVE_LIBS)
        target_link_libraries(openttd_rust INTERFACE "${RUST_LIB}")
    endforeach()
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND OpusFile_FOUND)
    # vcpkg's static library is on no search path and needs opus and ogg, which its target names.
    target_link_libraries(openttd_rust INTERFACE OpusFile::opusfile)
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND LIBLZMA_FOUND)
    # Likewise.
    target_link_libraries(openttd_rust INTERFACE LibLZMA::LibLZMA)
endif()
if(CMAKE_SYSTEM_NAME STREQUAL "Windows" AND ZLIB_FOUND)
    # Likewise.
    target_link_libraries(openttd_rust INTERFACE ZLIB::ZLIB)
endif()
if(unofficial-breakpad_FOUND AND RUST_HOST STREQUAL "x86_64-unknown-linux-gnu")
    # vcpkg's library, which is on no search path. It needs the C++ runtime, as every program here does.
    target_link_libraries(openttd_rust INTERFACE unofficial::breakpad::libbreakpad_client)
endif()
target_compile_definitions(openttd_rust INTERFACE WITH_RUST)

if(CMAKE_SYSTEM_NAME STREQUAL "Windows")
    # Public symbols in actual MSVC linker maps establish archive linkage.
    target_link_options(openttd_rust INTERFACE "/MAP:${CMAKE_BINARY_DIR}/$<TARGET_PROPERTY:NAME>.map")
endif()

# Native oracles add code only; each executable links exactly one Rust archive.
set(RUST_TEST_SUPPORT_KIND STATIC IMPORTED)
if(RUST_SHARED_TEST_ARCHIVE)
    set(RUST_TEST_SUPPORT_KIND INTERFACE)
    add_custom_target(openttd_rust_native_test_support_build)
    add_dependencies(openttd_rust_native_test_support_build openttd_rust_build)
elseif(NOT OPTION_TOOLS_ONLY)
    set(RUST_TEST_TARGET_DIR "${CMAKE_BINARY_DIR}/cargo-native-test-support")
    set(RUST_TEST_ARCHIVE "${RUST_TEST_TARGET_DIR}/${RUST_TARGET}/release/${RUST_ARCHIVE_NAME}")
    set(RUST_TEST_FEATURES "openttd-kernels/native-test-support")
    if(RUST_FEATURES)
        string(APPEND RUST_TEST_FEATURES ",${RUST_FEATURES}")
    endif()
    file(GENERATE OUTPUT "${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
        CONTENT "${RUST_CONFIGURATION}features=${RUST_TEST_FEATURES}\n")
    add_custom_command(OUTPUT "${RUST_TEST_ARCHIVE}"
        COMMAND ${CMAKE_COMMAND} -E env ${RUST_BUILD_ENV} "CARGO_TARGET_DIR=${RUST_TEST_TARGET_DIR}" "${CMAKE_COMMAND}"
            "-DCARGO=${CARGO_EXECUTABLE}" "-DSOURCE=${CMAKE_SOURCE_DIR}" "-DTARGET=${RUST_TARGET}"
            "-DFEATURES=${RUST_TEST_FEATURES}" "-DLOG=${CMAKE_BINARY_DIR}/rust-native-test-build.log"
            "-DCONFIGURATION=${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
            -P "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        DEPENDS ${RUST_INPUTS} "${RUST_MASTER_LANG_FILE}" ${RUST_SETTING_TABLES} "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
            "${CMAKE_SOURCE_DIR}/rust-toolchain.toml" "${CMAKE_SOURCE_DIR}/cmake/BuildRust.cmake"
            "${CMAKE_SOURCE_DIR}/cmake/Rust.cmake"
            "${CMAKE_BINARY_DIR}/rust-native-test-build-configuration.txt"
        COMMENT "Building native-test Rust support for ${RUST_TARGET}" VERBATIM)
    add_custom_target(openttd_rust_native_test_support_build DEPENDS "${RUST_TEST_ARCHIVE}")
endif()
if(NOT OPTION_TOOLS_ONLY)
    add_library(openttd_rust_native_test_support ${RUST_TEST_SUPPORT_KIND})
endif()
if(RUST_SHARED_TEST_ARCHIVE)
    target_link_libraries(openttd_rust_native_test_support INTERFACE openttd_rust)
elseif(NOT OPTION_TOOLS_ONLY)
    set_target_properties(openttd_rust_native_test_support PROPERTIES IMPORTED_LOCATION "${RUST_TEST_ARCHIVE}")
    add_dependencies(openttd_rust_native_test_support openttd_rust_native_test_support_build)
    foreach(RUST_PROPERTY INTERFACE_COMPILE_DEFINITIONS INTERFACE_LINK_LIBRARIES INTERFACE_LINK_OPTIONS)
        get_target_property(RUST_VALUE openttd_rust ${RUST_PROPERTY})
        if(RUST_VALUE)
            set_property(TARGET openttd_rust_native_test_support PROPERTY ${RUST_PROPERTY} "${RUST_VALUE}")
        endif()
    endforeach()
endif()

include("${CMAKE_CURRENT_LIST_DIR}/RustAbi.cmake")
