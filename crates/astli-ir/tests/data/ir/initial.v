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
  output wire [7:0] rows_o,
  output wire [3:0] low,
  output wire [3:0] through,
  output wire [3:0] unwritten
);
  wire [31:0] rom;
  wire [7:0] tripled;
  wire [11:0] fields;
  wire [7:0] counted;
  wire [7:0] partial;
  wire [31:0] some_rows;
  wire [31:0] any_row;
  wire [7:0] loaded;
  wire [7:0] copied;
  wire [3:0] \bus.fixed ;
  wire [3:0] \bus.driven ;
  wire [5:0] v6_at = at * 6'd8;
  wire [7:0] v6 = v6_at < 6'd32 ? rom[v6_at[4:0] +: 8] : 8'bx;
  wire [7:0] v10 = {fields[3:0], fields[11:8]};
  wire [7:0] v11 = tripled ^ v10;
  wire [7:0] v14 = x + 8'h3;
  wire [5:0] v27_at = at * 6'd8;
  wire [31:0] v27 = (any_row & ~({24'h0, {8{1'b1}}} << v27_at)) | ({24'h0, x} << v27_at);
  wire [5:0] v30_at = at * 6'd8;
  wire [7:0] v30 = v30_at < 6'd32 ? some_rows[v30_at[4:0] +: 8] : 8'bx;
  wire [5:0] v33_at = at * 6'd8;
  wire [7:0] v33 = v33_at < 6'd32 ? any_row[v33_at[4:0] +: 8] : 8'bx;
  wire [7:0] v34 = v30 ^ v33;
  assign unwritten = 4'h9;
  assign rom = 32'h44332211;
  assign tripled = 8'hf;
  assign fields = 12'h653;
  assign looked_up = v6;
  assign computed = v11;
  assign local_o = v14;
  reg [7:0] r9;
  always @(posedge clk)
    r9 <= x;
  assign counted = r9;
  assign counted_o = counted;
  reg [3:0] r12;
  always @(posedge clk)
    r12 <= x[3:0];
  assign partial[5:2] = r12;
  assign partial_o = partial;
  assign low[0] = x[0];
  reg [7:0] r17;
  always @(posedge clk)
    r17 <= x;
  assign some_rows[15:8] = r17;
  reg [31:0] r18;
  always @(posedge clk)
    r18 <= v27;
  assign any_row = r18;
  assign rows_o = v34;
  assign kept_o = 8'h0;
  assign through = \bus.driven ;
  assign \bus.fixed  = 4'h7;
  assign low[3:1] = 3'h6;
  assign partial[1:0] = 2'h1;
  assign partial[7:6] = 2'h1;
  assign some_rows[7:0] = 8'h1;
  assign some_rows[31:16] = 16'h403;
  user u_user (
    .\bus.fixed (\bus.fixed ),
    .\bus.driven (\bus.driven )
  );
endmodule
// 22:22: this initial value is left out of the Verilog
// 41:15: this initial value is left out of the Verilog
// 45:15: this initial value is left out of the Verilog
// 50:15: this initial value is left out of the Verilog
// 50:57: this initial value is left out of the Verilog
// 56:15: this initial value is left out of the Verilog
// 56:30: this initial value is left out of the Verilog
// 57:3: what this `initial` writes is left out of the Verilog
// 12:15: this initial value is left out of the Verilog

module user (
  input wire [3:0] \bus.fixed ,
  output wire [3:0] \bus.driven 
);
  wire [3:0] v1 = ~\bus.fixed ;
  assign \bus.driven  = v1;
endmodule
