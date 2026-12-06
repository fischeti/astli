// A name two wildcard imports of one scope provide different declarations
// of. A name the scope declares or imports by name wins first, as does a
// wildcard import of an inner scope; one declaration reached through two
// packages, an import below the use and a package no file declares keep the
// use silent.
package p;
  localparam int W = 1;
  typedef logic [3:0] state_e;
  localparam int Only = 3;
endpackage

package q;
  localparam int W = 2;
  typedef logic [7:0] state_e;
endpackage

package r;
  import p::W;
  export p::W;
endpackage

module t (output logic [7:0] y, output logic [7:0] z);
  import p::*;
  import q::*;
  state_e s;
  assign y = W + Only;
  assign z = s;
endmodule

module declared (output logic [7:0] y);
  import p::*;
  import q::*;
  localparam int W = 3;
  assign y = W;
endmodule

module by_name (output logic [7:0] y);
  import p::*;
  import q::*;
  import q::W;
  assign y = W;
endmodule

module inner (output logic [7:0] y);
  import p::*;
  function automatic int f();
    import q::*;
    return W;
  endfunction
  assign y = f();
endmodule

module exported (output logic [7:0] y);
  import p::*;
  import r::*;
  assign y = W;
endmodule

module below (output logic [7:0] y);
  import p::*;
  assign y = W;
  import q::*;
endmodule

module unknown (output logic [7:0] y);
  import p::*;
  import nowhere_pkg::*;
  assign y = W;
endmodule
