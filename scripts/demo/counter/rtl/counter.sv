module counter #(parameter int unsigned Width=8)(input logic clk_i,input logic rst_ni,
input logic en_i,output logic [Width-1:0] count_o);
always_ff @(posedge clk_i or negedge rst_ni) begin if(!rst_ni) count_o<='0; else if(en_i) count_o=count_o+1; end
endmodule
