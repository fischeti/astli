// Nothing here hides a name: siblings, a declaration above a block and
// below it, a module named as a signal, a port of the module, an instance,
// and a package's name not brought in.
package p;
  localparam int Depth = 8;
endpackage

module fifo;
endmodule

module silent (
  input  logic [3:0] a,
  output logic [3:0] y
);
  logic [3:0] left, right;

  always_comb begin : one
    logic [3:0] tmp;
    tmp = a;
  end

  always_comb begin : two
    logic [3:0] tmp;
    tmp = ~a;
  end

  // Declared below the block, so not yet there when the block's is.
  always_comb begin : three
    logic [3:0] later;
    later = a;
  end
  logic [3:0] later;

  if (1) begin : gen_a
    logic [3:0] x;
  end else begin : gen_b
    logic [3:0] x;
  end

  // A signal named as a module is no hiding of it.
  logic fifo;
  logic [3:0] p;

  function automatic logic [3:0] f(input logic [3:0] fx);
    logic [3:0] local_v;
    local_v = fx;
    return local_v;
  endfunction

  assign y = left ^ right ^ f(a) ^ later;
endmodule
