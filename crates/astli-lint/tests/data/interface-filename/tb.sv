// A file named for a module it declares is found by that module's name, so
// the interface beside it need not be named as the file is.
interface tb_if;
  logic valid;
endinterface

module tb;
  tb_if bus ();
endmodule
