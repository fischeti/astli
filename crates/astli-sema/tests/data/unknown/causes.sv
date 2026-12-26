// Each cause of an unknown at a definition's defaults, and the reason it
// gives what is computed from it.
package twice;
  localparam int P = 1;
  localparam int R = 1;
endpackage

package twice;
  localparam int P = 2;
  localparam int Q = 3;
endpackage

module causes #(parameter int K) (input logic [3:0] a, output logic [3:0] y);
  // Not modelled: a specifier that needs the instance's path, and what an
  // associative array holds.
  localparam string Path = $sformatf("%m");
  localparam int Codes[string] = '{"a": 1};
  localparam int Code = Codes["a"];
  // What only running the design decides.
  assign y = a + 1;
  // No value: an operand `%` does not take.
  localparam real Rem = 1.5 % 2.0;
  // A name nothing declares.
  localparam int Nowhere = undeclared;
  // A member of a package two files declare.
  localparam int Kept = twice::P;
  // A member of a block a construct sema cannot decide may build.
  if (K > 0) begin : g_maybe
    localparam int Inner = 1;
  end
  localparam int Through = g_maybe.Inner;
  // A parameter given no value.
  localparam int Twice_K = K * 2;
  // A constant function that never ends.
  function automatic int spin();
    while (1) ;
    return 0;
  endfunction
  localparam int Spun = spin();
  // A parameter defined by itself.
  localparam int Self = Self + 1;
endmodule

// What only the other package of the name declares, by name or through a
// wildcard import.
module imports_twice;
  import twice::*;
  localparam int Named = twice::Q;
  localparam int Imported = Q;
endmodule

// What only the package not kept declares, through one that exports it.
package relay;
  import twice::*;
  export twice::*;
endpackage

module exports_twice;
  import relay::*;
  localparam int Named = relay::R;
  localparam int Imported = R;
endmodule

// A value computed from two unknowns keeps the reason of the first.
module cascade;
  localparam int Unresolved = undeclared;
  localparam real Invalid = 1.5 % 2.0;
  localparam int Left = Unresolved + Invalid;
  localparam int Right = Invalid + Unresolved;
  localparam int Deeper = (Left * 2) - Right;
endmodule
