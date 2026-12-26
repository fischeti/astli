module top (
  input wire clk_i,
  input wire rst_ni,
  input wire rst_i,
  input wire clr_i,
  input wire en_i,
  input wire sel_i,
  input wire [7:0] a_i,
  input wire [7:0] b_i,
  output wire [7:0] plain_o,
  output wire [7:0] enabled_o,
  output wire [7:0] sync_o,
  output wire [7:0] async_o,
  output wire [7:0] high_o,
  output wire [7:0] cleared_o,
  output wire [7:0] unreset_o,
  output wire [7:0] split_o,
  output wire [7:0] blocked_o,
  output wire [7:0] held_o,
  output wire [7:0] swapped_o,
  output wire [7:0] last_o,
  output wire [7:0] delayed_o,
  output wire [7:0] only_reset_o,
  output wire falling_o,
  output wire seen_o,
  output wire [7:0] tied_o,
  output wire [7:0] chained_o,
  output wire [15:0] fields_o
);
  wire [7:0] tied;
  wire [7:0] first;
  wire [7:0] second;
  wire [15:0] pairs;
  wire [7:0] v9 = sel_i ? a_i : b_i;
  wire v12 = ~rst_ni;
  wire [7:0] v16 = v12 ? 8'h0 : a_i;
  wire v17 = v12 | en_i;
  wire v32 = clr_i | 1'h0;
  wire [7:0] v35 = v32 ? 8'h0 : a_i;
  wire v45 = rst_ni & en_i;
  wire [7:0] v61 = a_i ^ b_i;
  wire v62 = v61[0];
  wire v64 = v62 & en_i;
  wire [3:0] v71 = sel_i ? swapped_o[3:0] : a_i[3:0];
  wire [3:0] v78 = sel_i ? b_i[3:0] : a_i[5:2];
  wire [1:0] v81 = en_i ? 2'h0 : a_i[1:0];
  wire [3:0] v83 = en_i ? 4'h0 : v78;
  wire [1:0] v85 = en_i ? 2'h0 : a_i[7:6];
  wire [7:0] v86 = {v85, v83, v81};
  reg [7:0] r0;
  always @(posedge clk_i)
    r0 <= a_i;
  assign plain_o = r0;
  reg r1;
  always @(negedge clk_i)
    r1 <= a_i[0];
  assign falling_o = r1;
  reg [7:0] r2;
  always @(posedge clk_i)
    if (en_i) r2 <= v9;
  assign enabled_o = r2;
  reg [7:0] r3;
  always @(posedge clk_i)
    if (v17) r3 <= v16;
  assign sync_o = r3;
  reg [7:0] r4;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r4 <= 8'h5a;
    else if (en_i) r4 <= a_i;
  assign async_o = r4;
  reg [7:0] r5;
  always @(posedge clk_i or posedge rst_i)
    if (rst_i) r5 <= 8'hff;
    else r5 <= a_i;
  assign high_o = r5;
  reg [7:0] r6;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r6 <= 8'h0;
    else r6 <= v35;
  assign cleared_o = r6;
  reg [7:0] r7;
  always @(posedge clk_i)
    if (rst_ni) r7 <= a_i;
  assign unreset_o = r7;
  reg [3:0] r8;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r8 <= 4'h3;
    else r8 <= b_i[3:0];
  assign split_o[3:0] = r8;
  reg [3:0] r9;
  always @(posedge clk_i)
    if (rst_ni) r9 <= b_i[7:4];
  assign split_o[7:4] = r9;
  reg [7:0] r10;
  always @(posedge clk_i)
    if (v45) r10 <= a_i;
  assign held_o = r10;
  reg [7:0] r11;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r11 <= 8'h11;
    else if (1'h0) r11 <= 8'bx;
  assign only_reset_o = r11;
  assign tied = 8'h3c;
  assign second = first;
  assign first = 8'h21;
  assign pairs[15:8] = 8'h12;
  assign pairs[7:4] = 4'h3;
  assign pairs[3:0] = second[3:0];
  reg [7:0] r18;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r18 <= 8'hc4;
    else r18 <= a_i;
  assign tied_o = r18;
  reg [7:0] r19;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r19 <= 8'h21;
    else r19 <= b_i;
  assign chained_o = r19;
  reg [7:0] r20;
  always @(posedge clk_i)
    r20 <= v61;
  assign blocked_o = r20;
  reg [3:0] r21;
  always @(posedge clk_i)
    if (sel_i) r21 <= swapped_o[7:4];
  assign swapped_o[3:0] = r21;
  reg [3:0] r22;
  always @(posedge clk_i)
    if (en_i) r22 <= v71;
  assign swapped_o[7:4] = r22;
  reg r23;
  always @(posedge clk_i)
    r23 <= v64;
  assign seen_o = r23;
  reg [7:0] r24;
  always @(posedge clk_i)
    r24 <= v86;
  assign last_o = r24;
  reg [7:0] r25;
  always @(posedge clk_i)
    r25 <= a_i;
  assign delayed_o = r25;
  reg [7:0] r27;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r27 <= 8'h13;
    else r27 <= a_i;
  assign fields_o[7:0] = r27;
  reg [7:0] r28;
  always @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) r28 <= 8'h21;
    else r28 <= a_i;
  assign fields_o[15:8] = r28;
endmodule
