module t (input logic clk);
  function automatic void f; endfunction : g
  function automatic void ok; endfunction : ok
  task automatic h; endtask : i
  property p; @(posedge clk) 1; endproperty : q
  sequence s; 1; endsequence : r
  clocking cb @(posedge clk); endclocking : db
  covergroup cg @(posedge clk); endgroup : dg
endmodule : x

interface ifc; endinterface : jfc
program prg; endprogram : qrg
package pkg; endpackage : qkg
checker chk; endchecker : dhk
class C; endclass : D
primitive udp (output y, input a);
  table 0 : 0; endtable
endprimitive : vdp
config cfg; design work.t; endconfig : dfg

// Right, and not compared.
module \esc$ ; endmodule : \esc$
module e; endmodule : \e
module m; endmodule : m
module `NAME; endmodule : other
module n; endmodule : `NAME
class K; function new; endfunction : new endclass : K
class L; extern function void f; endclass
function void L::f; endfunction : f
function void L::f; endfunction : L
