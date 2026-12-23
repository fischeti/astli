// A constant function sizes a dynamic array with `new[n]`, each element what
// one holds before it is written, or `new[n](a)`, which cuts `a` off or pads
// it. A negative size is an error; one only running decides, or past what an
// array may hold here, leaves the result unknown.
package p;
  function automatic int size(int n);
    int d [];
    d = new [n];
    return d.size();
  endfunction

  function automatic logic [31:0] packed_of(int n);
    byte d [] = new [n] ('{1, 2, 3});
    logic [31:0] bits;
    d = new [d.size() + 1] (d);
    foreach (d[i]) bits[8*i+:8] = d[i];
    return bits;
  endfunction

  function automatic logic [3:0] unwritten();
    logic d [] = new [2];
    return {d[0], 1'b1, d[1], 1'b0};
  endfunction

  function automatic int running();
    int d [] = new [$urandom];
    return d.size();
  endfunction

  // An array whose size is unknown hides nothing else.
  function automatic int apart();
    int kept = 3;
    int d [] = new [2];
    d = new [$urandom] (d);
    return kept;
  endfunction

  localparam int Sized = size(4);
  localparam int Empty = size(0);
  localparam int Negative = size(-1);
  localparam logic [31:0] Cut = packed_of(2);
  localparam logic [31:0] Padded = packed_of(3);
  localparam logic [3:0] Unwritten = unwritten();
  localparam int Running = running();
  localparam int Huge = size(100_000_000);
  localparam int Apart = apart();
endpackage
