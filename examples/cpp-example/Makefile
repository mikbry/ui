# Makefile for mikui C++ example
TARGET = mikui_cpp_example
CXX = g++
CXXFLAGS = -std=c++17 -Wall -Wextra -O2

# Paths
MIKUI_ROOT = ../..
MIKUI_C_TARGET = $(MIKUI_ROOT)/target/release
MIKUI_C_INCLUDE = $(MIKUI_ROOT)/crates/c/include
MIKUI_CPP_INCLUDE = $(MIKUI_ROOT)/bindings/cpp

# Source files
SOURCES = main.cpp

# Library paths and names
LDFLAGS = -L$(MIKUI_C_TARGET)
LIBS = -lmikui_c -ldl -lpthread -lm

# Include paths
INCLUDES = -I$(MIKUI_C_INCLUDE) -I$(MIKUI_CPP_INCLUDE)

# Default target
all: $(TARGET)

# Build the Rust library first
$(MIKUI_C_TARGET)/libmikui_c.a:
	cd $(MIKUI_ROOT) && cargo build --release -p mikui-c

# Generate the C header
$(MIKUI_C_INCLUDE)/mikui_c.h: $(MIKUI_C_TARGET)/libmikui_c.a
	# Header is generated as part of the build process

# Build the C++ example
$(TARGET): $(SOURCES) $(MIKUI_C_TARGET)/libmikui_c.a $(MIKUI_C_INCLUDE)/mikui_c.h
	$(CXX) $(CXXFLAGS) $(INCLUDES) $(SOURCES) $(LDFLAGS) $(LIBS) -o $(TARGET)

# Clean build artifacts
clean:
	rm -f $(TARGET)

# Clean everything including Rust artifacts
clean-all: clean
	cd $(MIKUI_ROOT) && cargo clean

# Run the example
run: $(TARGET)
	./$(TARGET)

# Install system dependencies (Ubuntu/Debian)
install-deps-ubuntu:
	sudo apt-get update
	sudo apt-get install -y build-essential g++ libc6-dev

# Install system dependencies (macOS)
install-deps-macos:
	# Assumes Xcode command line tools are installed
	@echo "Make sure Xcode command line tools are installed:"
	@echo "xcode-select --install"

.PHONY: all clean clean-all run install-deps-ubuntu install-deps-macos