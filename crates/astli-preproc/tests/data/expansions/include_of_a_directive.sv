// The operand of an `include is its `ifdef alone, not the name after it.
`include `ifdef A
`endif
`include`ifdef"a.svh"
logic a;
