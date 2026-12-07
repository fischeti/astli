// option: formals true
// With `formals`, a subroutine's formal named as a signal around it is
// reported, a port of the module included; one named as nothing is not.
module formals_on (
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

  function automatic logic [3:0] fresh(input logic [3:0] fresh_in);
    return fresh_in;
  endfunction

  assign y = mask(data, valid);
endmodule
