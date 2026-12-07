// By default, a subroutine's formal named as a signal around it is not
// reported: it is common, and mostly harmless.
module formals (
  input  logic [3:0] a,
  output logic [3:0] y
);
  logic [3:0] data;
  logic       valid;

  function automatic logic [3:0] mask(input logic [3:0] data, input logic valid);
    return valid ? data : '0;
  endfunction

  task automatic drive(output logic [3:0] y);
    y = mask(a, 1'b1);
  endtask

  assign y = mask(data, valid);
endmodule
