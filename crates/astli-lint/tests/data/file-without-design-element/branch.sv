// Every branch of a conditional is read, as no build is known: a module in
// one is enough, whichever a build takes.
`ifdef SYNTHESIS
module branch;
endmodule
`else
typedef logic [7:0] byte_t;
`endif
