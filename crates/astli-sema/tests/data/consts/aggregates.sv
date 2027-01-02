// Unpacked arrays and structs, packed structs and arrays by member and
// element, and type parameters. A pattern takes its shape from what it is
// assigned to: by position, by member name or index, by type, by default,
// which reaches into nested aggregates, repeated, and through a condition.
package p;
  typedef struct packed {
    logic [3:0] hi;
    logic [3:0] lo;
  } pair_t;
  typedef struct {
    int unsigned width;
    bit enable;
    pair_t pair;
  } cfg_t;
  parameter type word_t = logic [15:0];

  localparam int A [3] = '{1, 2, 3};
  localparam int B [4] = '{2{5, 6}};
  localparam int C [0:3] = '{1: 7, default: 0};
  localparam int D [2:0] = '{4, 5, 6};
  localparam E = D[0];
  localparam int F [2] = {8, 9};
  localparam pair_t G = '{hi: 4'hA, lo: 4'h5};
  localparam H = G.hi;
  localparam pair_t I = '{default: 4'h3};
  localparam cfg_t J = '{width: 32, enable: 1'b1, pair: '{4'h1, 4'h2}};
  localparam K = J.width + 1;
  localparam L = J.pair.lo;
  localparam cfg_t M = '{default: 0};
  localparam cfg_t N = '{bit: 1'b0, default: 1};
  localparam O = $bits(cfg_t);
  localparam P = $bits(A);
  localparam Q = $size(A);
  localparam logic [1:0][3:0] R = '{4'hC, 4'hD};
  localparam S = R[1];
  localparam T = $bits(word_t);
  localparam word_t U = '1;
  localparam V = $left(R, 2);
  localparam W = A[5];
  localparam pair_t X = pair_t'(8'h96);
  localparam Y = X.lo;
  localparam string Z [2] = '{"ab", "c"};
  localparam pair_t ZA = O > 0 ? '{hi: 4'h1, lo: 4'h2} : '{default: 0};
  localparam int ZB [2] = O == 0 ? '{1, 2} : '{3, 4};

  function automatic int sum(int values [3]);
    int total = 0;
    for (int i = 0; i < 3; i++) total += values[i];
    return total;
  endfunction

  function automatic pair_t swap(pair_t value);
    swap.hi = value.lo;
    swap.lo = value.hi;
  endfunction

  localparam AA = sum(A);
  localparam AB = swap(G);
  // A default is given to a packed union whole, not to its members.
  typedef struct packed {
    logic valid;
    union packed {
      logic [3:0] raw;
      struct packed {logic [1:0] high, low;} halves;
    } u;
  } tagged_t;
  localparam tagged_t ZZ = '{valid: 1'b1, default: 5};
  // A function's variable starts with the values its struct's members are
  // declared with, as does what an array has no element for, but a pattern
  // gives each member its own.
  typedef struct {
    int first = A[1] + 40;
    bit [3:0] none;
    int list [2] = '{1, 2};
  } preset_t;
  function automatic preset_t started(bit [3:0] none);
    started.none = none;
  endfunction
  localparam preset_t AC = started(4'h3);
  localparam preset_t AD [2] = '{default: 0};
  localparam AE = AD[5].first + AD[1].first;
  // An unpacked union's members share their bits, if all are packed.
  typedef union {
    bit [3:0] low;
    bit [7:0] all;
  } shared_t;
  function automatic shared_t written(bit [7:0] all);
    written.all = all;
  endfunction
  localparam AF = written(8'h8c);
  localparam AG = AF.low;
  function automatic bit [7:0] kept(bit [3:0] low);
    shared_t value [2];
    value[1] = written(8'hff);
    value[1].low = low;
    return value[1].all;
  endfunction
  localparam AH = kept(4'h3);
  typedef union {
    bit [7:0] bits;
    real number;
  } mixed_t;
  function automatic bit [7:0] lost(bit [7:0] bits);
    mixed_t value;
    value.bits = bits;
    return value.bits;
  endfunction
  localparam AI = lost(1);
endpackage
