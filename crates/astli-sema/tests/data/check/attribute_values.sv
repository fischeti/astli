// What an attribute's value names is its reader's: nothing is said of a name
// declared nowhere, a member no struct has, a name two imports provide, or a
// construct sema does not read.
package p;
  localparam int N = 1;
endpackage
package q;
  localparam int N = 2;
endpackage

module m;
  import p::*;
  import q::*;
  localparam struct packed { logic a; } S = '1;
  (* a = Nowhere, b = S.missing, c = N, d = nowhere(1), e = p::Missing *) logic x;
  (* f = {<< 8 {Nowhere}} *) logic y;
endmodule
