module top (
  input wire clk,
  input wire [1:0] at,
  input wire [7:0] x,
  output wire [7:0] looked_up,
  output wire [7:0] computed,
  output wire [7:0] kept_o,
  output wire [7:0] local_o,
  output wire [7:0] counted_o,
  output wire [7:0] partial_o,
  output wire [3:0] through,
  output wire [3:0] unwritten
);
  wire [31:0] rom;
  wire [7:0] tripled;
  wire [11:0] fields;
  wire [7:0] counted;
  wire [7:0] partial;
  wire [7:0] loaded;
  wire [7:0] copied;
  wire [3:0] \bus.fixed ;
  wire [3:0] \bus.driven ;
  wire [5:0] v6_at = at * 6'd8;
  wire [7:0] v6 = v6_at < 6'd32 ? rom[v6_at[4:0] +: 8] : 8'bx;
  wire [7:0] v10 = {fields[3:0], fields[11:8]};
  wire [7:0] v11 = tripled ^ v10;
  wire [7:0] v14 = x + 8'h3;
  wire [7:0] v22 = {4'h0, partial[3:0]};
  assign unwritten = 4'h9;
  assign rom = 32'h44332211;
  assign tripled = 8'hf;
  assign fields = 12'h653;
  assign looked_up = v6;
  assign computed = v11;
  assign local_o = v14;
  reg [7:0] r8;
  always @(posedge clk)
    r8 <= x;
  assign counted = r8;
  assign counted_o = counted;
  reg [3:0] r11;
  always @(posedge clk)
    r11 <= x[3:0];
  assign partial[3:0] = r11;
  assign partial_o = v22;
  assign kept_o = 8'h0;
  assign through = \bus.driven ;
  assign \bus.fixed  = 4'h7;
  user u_user (
    .\bus.fixed (\bus.fixed ),
    .\bus.driven (\bus.driven )
  );
endmodule
// 39:15: this initial value is left out of the Verilog
// 43:15: this initial value is left out of the Verilog
// 46:15: this initial value is left out of the Verilog
// 46:30: this initial value is left out of the Verilog
// 47:3: what this `initial` writes is left out of the Verilog
// 12:15: this initial value is left out of the Verilog

module user (
  input wire [3:0] \bus.fixed ,
  output wire [3:0] \bus.driven 
);
  wire [3:0] v1 = ~\bus.fixed ;
  assign \bus.driven  = v1;
endmodule
