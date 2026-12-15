// What a macro declares is the macro's to document.
`define MODULE(name) module name #(parameter int P = 1); endmodule
`MODULE(m)

`define BODY module from_body #(parameter int P = 1); endmodule

// One whose name a macro spells is reported at the call.
`define NAME named
module `NAME;
endmodule
