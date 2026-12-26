// A latch is what keeps the old value, and a variable whose old value
// nothing sees is none: a temporary the process reads only after
// assigning it, which nothing else reads. One read before it is assigned,
// or read elsewhere, keeps a value someone sees. Bits the process never
// writes are left to whatever else drives them. What a parameter turns off
// neither keeps a value nor reads one.
module kept_values #(
  parameter bit [1:0] Mode = 2'b10
) (
  input  logic       en_i,
  input  logic [3:0] d_i,
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o,
  output logic [3:0] e_o,
  output logic [3:0] f_o,
  output logic [3:0] g_o
);
  logic [3:0] tmp, acc, shared, unread;
  logic [7:0] wide;

  always_comb begin
    a_o = d_i;
    if (en_i) begin
      tmp = d_i + 4'd1;
      a_o = tmp;
    end
  end

  always_comb begin
    b_o = acc;
    if (en_i) acc = d_i;
  end

  always_comb begin
    if (en_i) shared = d_i;
    c_o = d_i;
  end
  assign e_o = shared ^ wide[7:4] ^ wide[3:0];

  always_comb begin
    wide[3:0] = d_i;
  end
  assign wide[7:4] = d_i;

  always_comb begin
    case (Mode)
      2'b00: if (en_i) f_o = d_i;
      2'b10: f_o = ~d_i;
    endcase
  end

  always_comb begin
    if (en_i) unread = d_i;
  end
  always_comb begin
    g_o = d_i;
    if (Mode == 2'b00) g_o = unread;
  end
endmodule
