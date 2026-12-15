// A name a macro expands to is reported, and not fixed: the macro spells
// it. A construct inside a macro's argument is not reported, since the
// macro may paste the argument into its name.
`define NAME(x) x``_m
`define WRAP(body) body

module `NAME(top);
endmodule

`WRAP(module inner; endmodule)
