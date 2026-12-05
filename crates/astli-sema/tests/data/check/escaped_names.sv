// An escaped identifier names what the simple identifier of its characters
// would, `\ab ` is `ab`, wherever it declares: a cover point, a cross, its
// bins, a clocking block, an enum member, a statement's label, a modport and
// what it imports. Only the name nothing declares is reported.
interface bus_if;
  logic v;
  modport \m.p (input v, import \f.n );
  function automatic void \f.n (); endfunction
endinterface

module user (bus_if.\m.p b);
  initial b.\f.n ();
endmodule

module m (input logic clk);
  bit [1:0] a, b;
  logic x;
  typedef enum {\A.b , B} e_t;
  e_t e = \A.b ;
  covergroup cg;
    cp_a : coverpoint a { bins \lo.w = {0}; }
    \c.p : coverpoint b;
    \ab : cross cp_a, \c.p { bins all = \ab ; }
    ab_too : cross ab, c.p;
  endgroup
  clocking \cb.a @(posedge clk);
    input x;
  endclocking
  initial @(\cb.a );
  initial @(\cb.b );
  initial begin
    \lab.l : assert (x);
    disable \lab.l ;
  end
endmodule
