module top (
  input wire clk
);
  wire seen;
  wire \b[0].clk ;
  wire \b[0].valid ;
  wire \b[0].ready ;
  wire [7:0] \b[0].data ;
  wire \b[0].seen ;
  wire \b[1].clk ;
  wire \b[1].valid ;
  wire \b[1].ready ;
  wire [7:0] \b[1].data ;
  wire \b[1].seen ;
  wire \one.clk ;
  wire \one.valid ;
  wire \one.ready ;
  wire [7:0] \one.data ;
  wire \one.seen ;
  wire \w.inner.clk ;
  wire \w.inner.valid ;
  wire \w.inner.ready ;
  wire [7:0] \w.inner.data ;
  wire \w.inner.seen ;
  wire \more[0].clk ;
  wire \more[0].valid ;
  wire \more[0].ready ;
  wire [7:0] \more[0].data ;
  wire \more[0].seen ;
  wire \more[1].clk ;
  wire \more[1].valid ;
  wire \more[1].ready ;
  wire [7:0] \more[1].data ;
  wire \more[1].seen ;
  wire \more[2].clk ;
  wire \more[2].valid ;
  wire \more[2].ready ;
  wire [7:0] \more[2].data ;
  wire \more[2].seen ;
  wire \more[3].clk ;
  wire \more[3].valid ;
  wire \more[3].ready ;
  wire [7:0] \more[3].data ;
  wire \more[3].seen ;
  wire v2 = \b[1].seen  & \w.inner.ready ;
  wire v20 = \b[0].valid  & \b[0].ready ;
  wire v24 = \b[1].valid  & \b[1].ready ;
  wire v28 = \one.valid  & \one.ready ;
  wire v33 = \w.inner.valid  & \w.inner.ready ;
  wire v37 = \more[0].valid  & \more[0].ready ;
  wire v41 = \more[1].valid  & \more[1].ready ;
  wire v45 = \more[2].valid  & \more[2].ready ;
  wire v49 = \more[3].valid  & \more[3].ready ;
  assign seen = v2;
  assign \b[0].clk  = clk;
  assign \b[1].clk  = clk;
  assign \one.clk  = clk;
  assign \more[0].clk  = clk;
  assign \more[1].clk  = clk;
  assign \more[2].clk  = clk;
  assign \more[3].clk  = clk;
  reg r8;
  always @(posedge \b[0].clk )
    r8 <= v20;
  assign \b[0].seen  = r8;
  reg r9;
  always @(posedge \b[1].clk )
    r9 <= v24;
  assign \b[1].seen  = r9;
  reg r10;
  always @(posedge \one.clk )
    r10 <= v28;
  assign \one.seen  = r10;
  assign \w.inner.clk  = 1'h0;
  reg r12;
  always @(posedge \w.inner.clk )
    r12 <= v33;
  assign \w.inner.seen  = r12;
  reg r13;
  always @(posedge \more[0].clk )
    r13 <= v37;
  assign \more[0].seen  = r13;
  reg r14;
  always @(posedge \more[1].clk )
    r14 <= v41;
  assign \more[1].seen  = r14;
  reg r15;
  always @(posedge \more[2].clk )
    r15 <= v45;
  assign \more[2].seen  = r15;
  reg r16;
  always @(posedge \more[3].clk )
    r16 <= v49;
  assign \more[3].seen  = r16;
  source u_first (
    .\out.valid (\b[0].valid ),
    .\out.ready (\b[0].ready ),
    .\out.data (\b[0].data )
  );
  source u_second (
    .\out.valid (\b[1].valid ),
    .\out.ready (\b[1].ready ),
    .\out.data (\b[1].data )
  );
  sink u_sink (
    .\in[0].valid (\b[0].valid ),
    .\in[0].ready (\b[0].ready ),
    .\in[0].data (\b[0].data ),
    .\in[1].valid (\b[1].valid ),
    .\in[1].ready (\b[1].ready ),
    .\in[1].data (\b[1].data )
  );
  sink u_slice (
    .\in[0].valid (\more[1].valid ),
    .\in[0].ready (\more[1].ready ),
    .\in[0].data (\more[1].data ),
    .\in[1].valid (\more[2].valid ),
    .\in[1].ready (\more[2].ready ),
    .\in[1].data (\more[2].data )
  );
  source u_inner (
    .\out.valid (\w.inner.valid ),
    .\out.ready (\w.inner.ready ),
    .\out.data (\w.inner.data )
  );
endmodule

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
