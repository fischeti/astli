// Runs a program on Verilator's model as `examples/simulate.rs` of `astli-sim`
// does on astli's.
#include <chrono>
#include <cstdio>

#include "Vbench.h"
#include "verilated.h"

int main(int argc, char **argv) {
  Verilated::commandArgs(argc, argv);
  Vbench top;
  auto clock = [&] {
    top.clk_i = 1;
    top.eval();
    top.clk_i = 0;
    top.eval();
  };
  top.rst_ni = 1;
  top.eval();
  top.rst_ni = 0;
  clock();
  top.load_en_i = 1;
  FILE *program = fopen(argv[1], "rb");
  uint64_t word = 0;
  for (uint32_t at = 0; fread(&word, 1, 8, program) > 0; at += 8) {
    top.load_addr_i = at;
    top.load_data_i = word;
    clock();
    word = 0;
  }
  top.load_en_i = 0;
  clock();
  top.rst_ni = 1;
  auto begun = std::chrono::steady_clock::now();
  uint64_t cycles = 0;
  for (; !top.done_o; cycles++) clock();
  std::chrono::duration<double> took = std::chrono::steady_clock::now() - begun;
  printf("%lu cycles, sum %08x, %.1f kHz\n", (unsigned long)cycles, top.sum_o,
         cycles / took.count() / 1e3);
}
