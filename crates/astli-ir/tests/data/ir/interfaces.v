// no top
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered
// 11:3: this `always_ff` is not lowered

module source (
  output wire \out.valid ,
  input wire \out.ready ,
  output wire [7:0] \out.data 
);
  wire [3:0] v2 = {{4{\out.ready }}};
  assign \out.valid  = 1'h1;
  assign \out.data [3:0] = v2;
endmodule

module sink (
  input wire \in[0].valid ,
  output wire \in[0].ready ,
  input wire [7:0] \in[0].data ,
  input wire \in[1].valid ,
  output wire \in[1].ready ,
  input wire [7:0] \in[1].data 
);
  assign \in[0].ready  = \in[0].valid ;
  assign \in[1].ready  = \in[1].valid ;
endmodule
