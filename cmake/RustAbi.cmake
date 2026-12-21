# Derive native ABI checks from the same declarations compiled by Rust.
# Generate once at configure time when missing (so post-configure tools and the output list see
# generated-abi/), then keep fragments updated at build time without reconfiguring on .rs edits.
# A content-stable filename manifest triggers a reconfigure only when the set of abi-* files changes.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
set(RUST_ABI_DIR "${CMAKE_BINARY_DIR}/generated-abi")
set(RUST_ABI_STAMP "${CMAKE_BINARY_DIR}/generated-abi.stamp")
set(RUST_ABI_MANIFEST "${CMAKE_BINARY_DIR}/generated-abi.manifest")
file(GLOB_RECURSE RUST_ABI_SRC_HEADERS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/*.h" "${CMAKE_SOURCE_DIR}/src/*.hpp")
file(GLOB_RECURSE RUST_ABI_TEST_HEADERS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/tests/*.h" "${CMAKE_SOURCE_DIR}/src/tests/*.hpp")
if(RUST_ABI_TEST_HEADERS)
    list(REMOVE_ITEM RUST_ABI_SRC_HEADERS ${RUST_ABI_TEST_HEADERS})
endif()
file(GLOB_RECURSE RUST_ABI_INPUTS CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/rust/*/src/*.rs" "${CMAKE_SOURCE_DIR}/src/rust/*.h*" "${CMAKE_SOURCE_DIR}/tools/migration/windows-abi/*.inc")
list(APPEND RUST_ABI_INPUTS ${RUST_ABI_SRC_HEADERS})
list(REMOVE_DUPLICATES RUST_ABI_INPUTS)
if(NOT IS_DIRECTORY "${RUST_ABI_DIR}" OR NOT EXISTS "${RUST_ABI_STAMP}" OR NOT EXISTS "${RUST_ABI_MANIFEST}")
    execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${RUST_ABI_DIR}"
        RESULT_VARIABLE RUST_ABI_RESULT)
    if(NOT RUST_ABI_RESULT EQUAL 0)
        message(FATAL_ERROR "Rust ABI generation failed")
    endif()
    file(GLOB RUST_ABI_INIT_OUTPUTS "${RUST_ABI_DIR}/abi-*")
    set(RUST_ABI_INIT_NAMES "")
    foreach(RUST_ABI_OUTPUT IN LISTS RUST_ABI_INIT_OUTPUTS)
        get_filename_component(RUST_ABI_NAME "${RUST_ABI_OUTPUT}" NAME)
        list(APPEND RUST_ABI_INIT_NAMES "${RUST_ABI_NAME}")
    endforeach()
    list(SORT RUST_ABI_INIT_NAMES)
    string(REPLACE ";" "\n" RUST_ABI_MANIFEST_TEXT "${RUST_ABI_INIT_NAMES}")
    if(RUST_ABI_MANIFEST_TEXT)
        string(APPEND RUST_ABI_MANIFEST_TEXT "\n")
    endif()
    file(WRITE "${RUST_ABI_MANIFEST}" "${RUST_ABI_MANIFEST_TEXT}")
    file(TOUCH "${RUST_ABI_STAMP}")
endif()
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${RUST_ABI_MANIFEST}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${CMAKE_CURRENT_LIST_FILE}")
file(GLOB RUST_ABI_OUTPUTS "${RUST_ABI_DIR}/abi-*")
add_custom_command(OUTPUT "${RUST_ABI_STAMP}" ${RUST_ABI_OUTPUTS}
    COMMAND "${Python3_EXECUTABLE}" "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${RUST_ABI_DIR}"
    COMMAND "${Python3_EXECUTABLE}" -c
        "import pathlib,sys; d,m=pathlib.Path(sys.argv[1]),pathlib.Path(sys.argv[2]); t='\\n'.join(sorted(p.name for p in d.glob('abi-*') if p.is_file()))+'\\n'; (m.exists() and m.read_text(encoding='utf-8')==t) or m.write_text(t,encoding='utf-8')"
        "${RUST_ABI_DIR}" "${RUST_ABI_MANIFEST}"
    COMMAND "${CMAKE_COMMAND}" -E touch "${RUST_ABI_STAMP}"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS ${RUST_ABI_INPUTS} "${CMAKE_SOURCE_DIR}/tools/generate-abi.py" "${CMAKE_CURRENT_LIST_FILE}"
    COMMENT "Generating Rust ABI headers" VERBATIM)
add_custom_target(openttd_rust_abi_gen DEPENDS "${RUST_ABI_STAMP}")
include_directories("${RUST_ABI_DIR}" "${CMAKE_SOURCE_DIR}/src/rust")
