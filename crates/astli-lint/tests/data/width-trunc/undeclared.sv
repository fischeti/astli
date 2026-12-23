// An argument in an override of a module no file declares is sized, as one
// in its connections is.
module top (input logic [7:0] a_i);
  function automatic int half(input logic [3:0] n);
    return int'(n) / 2;
  endfunction
  localparam logic [7:0] Wide = 8'd200;
  cell_i #(.W(half(Wide))) u_cell (.a(half(a_i)));
endmodule
