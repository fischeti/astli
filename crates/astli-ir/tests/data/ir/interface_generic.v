module top (
  input wire clk
);
  wire \one.clk ;
  wire \one.valid ;
  wire \one.ready ;
  wire [7:0] \one.data ;
  wire \one.seen ;
  assign \one.clk  = clk;
  any u_any (
    .\it.clk (\one.clk ),
    .\it.valid (\one.valid ),
    .\it.ready (\one.ready ),
    .\it.data (\one.data ),
    .\it.seen (\one.seen )
  );
endmodule

module any (
  inout wire \it.clk ,
  inout wire \it.valid ,
  inout wire \it.ready ,
  inout wire [7:0] \it.data ,
  inout wire \it.seen 
);
  wire [3:0] v3 = {\it.data [2:0], \it.ready };
  assign \it.valid  = \it.seen ;
  assign \it.data [7:4] = v3;
endmodule
