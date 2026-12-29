module top (
  input wire \in[0].valid ,
  output wire \in[0].ready ,
  input wire [3:0] \in[0].data ,
  input wire [1:0] \in[0].extra ,
  input wire \in[0].seen ,
  input wire \in[1].valid ,
  output wire \in[1].ready ,
  input wire [3:0] \in[1].data ,
  input wire [1:0] \in[1].extra ,
  input wire \in[1].seen ,
  output wire \out.valid ,
  input wire \out.ready ,
  output wire [3:0] \out.data ,
  output wire [1:0] \out.extra ,
  output wire \down.valid ,
  input wire \down.ready ,
  output wire [3:0] \down.data ,
  output wire [1:0] \down.extra 
);
  wire v2 = \in[0].valid  & \in[1].valid ;
  assign \out.valid  = v2;
  assign \out.data  = \in[0].data ;
  assign \out.extra  = \in[1].extra ;
  assign \in[0].ready  = \out.ready ;
  assign \in[1].ready  = \out.ready ;
  source u_source (
    .\out.valid (\down.valid ),
    .\out.ready (\down.ready ),
    .\out.data (\down.data ),
    .\out.extra (\down.extra )
  );
endmodule

module source (
  output wire \out.valid ,
  input wire \out.ready ,
  output wire [3:0] \out.data ,
  output wire [1:0] \out.extra 
);
  wire [3:0] v2 = {{4{\out.ready }}};
  assign \out.valid  = \out.ready ;
  assign \out.data  = v2;
  assign \out.extra  = 2'h2;
endmodule
