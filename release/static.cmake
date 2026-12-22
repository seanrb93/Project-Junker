# Makes SDL use the C runtime that is built into the program, as +crt-static has the rest do.
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreaded CACHE STRING "" FORCE)
