// A macro's body is text, so a module written in one declares nothing until
// a call expands it.
`define DECLARE(name) module name; endmodule
