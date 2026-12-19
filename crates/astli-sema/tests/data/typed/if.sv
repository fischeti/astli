// A generate `if` stands as the block its taken arm builds; the arm not
// taken is not there.
module top #(parameter int W = 8) (output logic [W-1:0] y);
  if (W > 4) begin : wide
    assign y = '1;
  end else begin : narrow
    assign y = '0;
  end
  if (W < 4) begin : never
    logic unused;
  end
endmodule
