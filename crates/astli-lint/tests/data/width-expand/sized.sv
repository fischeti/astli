// An operand written with a size makes its operation that wide, however few
// bits its value needs, mixed with what is not a constant or not.
module sized (
  input  int unsigned      idx_i,
  input  logic [7:0]       a_i,
  output longint unsigned  z_o,
  output longint unsigned  base_o,
  output logic [127:0]     wide_o
);
  assign z_o = 64'h3000000 + (idx_i * 64'h4);
  assign z_o = idx_i + 64'h1;
  assign z_o = -(idx_i * 64'h4);

  function automatic longint unsigned base_addr(int unsigned idx);
    return 64'h3000000 + (idx * 64'h4);
  endfunction
  assign base_o = base_addr(idx_i);

  // Still extended, from the width written.
  assign wide_o = idx_i * 64'h4;
  // A constant written without a size counts only its value's bits.
  assign wide_o = a_i + 1;
endmodule
