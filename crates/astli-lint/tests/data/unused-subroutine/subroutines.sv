// A function or task nothing calls is reported; one called in an expression,
// as a statement, from another subroutine, or named where it is passed is
// used. A DPI import has no body to have left over.
module m (
  input  logic [3:0] a,
  output logic [3:0] y
);
  function automatic logic [3:0] next_state(input logic [3:0] x);
    return x + 1;
  endfunction

  function automatic logic [3:0] next_state_q(input logic [3:0] x);
    return x + 2;
  endfunction

  task automatic spare_task;
    $display("spare");
  endtask

  task automatic report;
    $display("report");
  endtask

  function automatic void helper();
    report();
  endfunction

  function automatic void nobody_calls_me();
    helper();
  endfunction

  import "DPI-C" function int c_add(int a, int b);

  assign y = next_state_q(a);
  initial helper();
endmodule
