// An image read into a memory from its last address down.
module top;
  logic [3:0] bits [0:3];

  initial begin
    $readmemb("tests/data/images/image.bin", bits, 3, 0);
    $display("%b %b %b %b", bits[0], bits[1], bits[2], bits[3]);
    $finish;
  end
endmodule
