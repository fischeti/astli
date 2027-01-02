// What is read from outside: images of memories, and the plusargs of the test.
module rom (
  input  logic [1:0] addr_i,
  output logic [7:0] data_o
);
  logic [7:0] mem [4];
  initial $readmemh("tests/data/images/image.hex", mem);
  assign data_o = mem[addr_i];
endmodule

module top;
  logic [1:0] addr;
  logic [7:0] data;
  logic [11:0] wide [7:0];
  logic [3:0] bits [0:3];
  int number = -1;
  logic [63:0] hex;
  real ratio;
  string name = "none";

  rom i_rom (.addr_i(addr), .data_o(data));

  initial begin
    for (int i = 0; i < 4; i++) begin
      addr = 2'(i);
      #1 $display("rom[%0d] = %h", i, data);
    end
    foreach (wide[i]) wide[i] = '0;
    $readmemh("tests/data/images/image.hex", wide, 2);
    $display("%h %h %h %h %h", wide[1], wide[2], wide[3], wide[5], wide[6]);
    $readmemb("tests/data/images/image.bin", bits);
    $display("%b %b %b %b", bits[0], bits[1], bits[2], bits[3]);
    if ($value$plusargs("number=%d", number)) $display("number %0d", number);
    if ($value$plusargs("hex=%h", hex)) $display("hex %h", hex);
    if ($value$plusargs("ratio=%f", ratio)) $display("ratio %f", ratio);
    if ($value$plusargs("name=%s", name)) $display("name %s", name);
    if (!$value$plusargs("other=%d", number)) $display("no other, %0d", number);
    if ($test$plusargs("num")) $display("a number is given");
    $finish;
  end
endmodule
