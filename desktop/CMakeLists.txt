cmake_minimum_required(VERSION 3.21)

file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/../VERSION" FLOW_VERSION LIMIT_COUNT 1)
project(flow-desktop VERSION ${FLOW_VERSION} LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

# Warnings are errors: a codebase that learns to ignore its warnings never unlearns it.
add_compile_options(-Wall -Wextra -Wpedantic -Werror)

# 6.4 is Ubuntu 24.04's, the oldest the release supports.
find_package(Qt6 6.4 REQUIRED COMPONENTS Core Gui Network OpenGL QmlIntegration Quick Test)
find_package(PkgConfig REQUIRED)
pkg_check_modules(mpv REQUIRED IMPORTED_TARGET mpv)

qt_add_executable(flow-desktop src/main.cpp src/catalogue.cpp src/player.cpp
    src/videoitem.cpp)
target_include_directories(flow-desktop PRIVATE src)
# The prefix is said, and the file aliased: the default moved between Qt 6.4 and 6.5.
set_source_files_properties(qml/Main.qml PROPERTIES QT_RESOURCE_ALIAS Main.qml)
qt_add_qml_module(flow-desktop
    URI Flow
    VERSION 1.0
    RESOURCE_PREFIX /qt/qml
    QML_FILES qml/Main.qml)
target_compile_definitions(flow-desktop PRIVATE FLOW_VERSION="${PROJECT_VERSION}")
target_link_libraries(flow-desktop PRIVATE Qt6::Core Qt6::Gui Qt6::Network Qt6::OpenGL Qt6::Quick
    PkgConfig::mpv)

include(GNUInstallDirs)
install(TARGETS flow-desktop RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES ../packaging/flow.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES ../assets/logos/flow-mark-dark.svg RENAME flow.svg
    DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps)

enable_testing()
qt_add_executable(player-test tests/player_test.cpp src/player.cpp)
target_include_directories(player-test PRIVATE src)
target_link_libraries(player-test PRIVATE Qt6::Network Qt6::QmlIntegration Qt6::Test PkgConfig::mpv)
add_test(NAME plays COMMAND player-test)
qt_add_executable(videoitem-test tests/videoitem_test.cpp src/player.cpp src/videoitem.cpp)
target_include_directories(videoitem-test PRIVATE src)
target_link_libraries(videoitem-test PRIVATE Qt6::Quick Qt6::OpenGL Qt6::Test PkgConfig::mpv)
add_test(NAME draws COMMAND videoitem-test)
qt_add_executable(catalogue-test tests/catalogue_test.cpp src/catalogue.cpp)
target_include_directories(catalogue-test PRIVATE src)
target_link_libraries(catalogue-test PRIVATE Qt6::Network Qt6::QmlIntegration Qt6::Test)
add_test(NAME lists COMMAND catalogue-test)
add_test(NAME reports-version COMMAND flow-desktop --version)
set_tests_properties(reports-version PROPERTIES PASS_REGULAR_EXPRESSION "^flow-desktop ${PROJECT_VERSION}")
add_test(NAME checks-startup COMMAND flow-desktop --check-startup)
set_tests_properties(checks-startup PROPERTIES ENVIRONMENT QT_QPA_PLATFORM=offscreen)
# The guards run here too: a check that only ever runs on a server is a check nobody notices
# going quiet.
find_package(Python3 REQUIRED COMPONENTS Interpreter)
foreach(guard nothing_talks_to_the_console bytes_stay_utf8)
    add_test(NAME ${guard} COMMAND Python3::Interpreter ${CMAKE_CURRENT_SOURCE_DIR}/../tools/${guard}.py)
endforeach()
