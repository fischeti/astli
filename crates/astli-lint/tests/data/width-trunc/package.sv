// What a package declares is checked whether or not a top uses it: it has
// no parameters, so its values are the same wherever it is imported.
package p_pkg;
  localparam logic [3:0] Used = 5'd17;
  localparam logic [3:0] Unused = 5'd18;

  function automatic logic [3:0] narrow(logic [4:0] v);
    return v;
  endfunction
endpackage

module top (
  input  logic [4:0] v_i,
  output logic [3:0] y_o
);
  import p_pkg::*;
  assign y_o = narrow(v_i) ^ Used;
endmodule
