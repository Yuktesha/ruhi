cmake_minimum_required(VERSION 3.20)
project(fcitx5-ruhi VERSION 1.0.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

include(GNUInstallDirs)

find_package(Fcitx5Core 5.1 REQUIRED)
find_package(nlohmann_json REQUIRED)

set(RUHI_SESSION_LIB_DIR
    "${CMAKE_CURRENT_SOURCE_DIR}/../ruhi-session/target/release"
    CACHE PATH "Directory containing compiled libruhi_session shared library"
)

find_library(RUHI_SESSION_LIB
    NAMES ruhi_session
    PATHS "${RUHI_SESSION_LIB_DIR}"
    NO_DEFAULT_PATH
)

if(NOT RUHI_SESSION_LIB)
    find_library(RUHI_SESSION_LIB NAMES ruhi_session REQUIRED)
endif()

add_library(ruhi MODULE
    src/ruhi_fcitx5.cpp
)

set_target_properties(ruhi PROPERTIES
    PREFIX ""
    CXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
    BUILD_RPATH "${RUHI_SESSION_LIB_DIR}"
)

target_compile_options(ruhi PRIVATE -Wall -Wextra)

target_include_directories(ruhi PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/src"
    "${CMAKE_CURRENT_SOURCE_DIR}/../ruhi-session/include"
)

target_link_libraries(ruhi PRIVATE
    Fcitx5::Core
    nlohmann_json::nlohmann_json
    "${RUHI_SESSION_LIB}"
)

install(TARGETS ruhi
    LIBRARY DESTINATION "${CMAKE_INSTALL_LIBDIR}/fcitx5"
)

install(FILES data/ruhi.conf
    DESTINATION "${CMAKE_INSTALL_DATADIR}/fcitx5/addon"
)

install(FILES data/ruhi-im.conf
    DESTINATION "${CMAKE_INSTALL_DATADIR}/fcitx5/inputmethod"
    RENAME ruhi.conf
)

install(FILES ../assets/ICON.svg
    DESTINATION "${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps"
    RENAME fcitx-ruhi.svg
)

enable_testing()

add_executable(test_ruhi_session_cabi
    tests/test_ruhi_session_cabi.cpp
)

target_compile_options(test_ruhi_session_cabi PRIVATE -Wall -Wextra)

target_include_directories(test_ruhi_session_cabi PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/../ruhi-session/include"
)

target_link_libraries(test_ruhi_session_cabi PRIVATE
    nlohmann_json::nlohmann_json
    "${RUHI_SESSION_LIB}"
    pthread
    dl
)

set_target_properties(test_ruhi_session_cabi PROPERTIES
    BUILD_RPATH "${RUHI_SESSION_LIB_DIR}"
)

add_test(NAME ruhi_session_cabi COMMAND test_ruhi_session_cabi)
